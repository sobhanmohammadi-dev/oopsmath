//! The rulebook of a world: the server runs the enabled Rasa rules of `places.ron` every second,
//! edge triggered, and answers the calls a rule makes to the game through [`shared::world::Host`].
//!
//! The host API (every `namespace.name` a rule can call) is documented in
//! `docs/reference/rasa.md`. The panels a rule opens are kept here while they wait for an answer;
//! the server sends them with `ShowRulePanel` and the clients answer with `RespondRulePanel`.

use std::collections::{BTreeMap, HashMap, HashSet};

use bevy::math::{IVec3, Vec3};
use bevy_renet::RenetServer;
use shared::messages::{PlayerId, ServerToClientMessage};
use shared::players::skin::PlayerSkin;
use shared::world::rulebook::clean_texts;
use shared::world::{
    global_block_to_chunk_pos, parse, sanitize_rules, BlockData, BlockDirection, BlockId,
    DummyAnimation, DummyData, Host, ItemId, ItemStack, ItemType, MobKind, PanelTexts, Program, Rule,
    RulePanelKind, RulePanelResponse, RulePanelSpec, ServerMob, Value,
};

use crate::solo::mob::add_mob;
use crate::solo::network::extensions::SendGameMessageExtension;
use crate::solo::world::data::ServerWorldMap;

/// Ticks between two checks of the rules: one second.
pub const RULE_PERIOD_TICKS: u64 = shared::TICKS_PER_SECOND as u64;
/// Ticks between two shows of a notification of a rule whose actions only show a panel, while
/// the condition of the rule stays true: a hint or a warning comes back until the player
/// changes what is wrong.
pub const NOTIFY_REPEAT_TICKS: u64 = 8 * shared::TICKS_PER_SECOND as u64;
/// The largest box `block.destroy` accepts, in blocks on each side.
pub const MAX_DESTROY_SIDE: i32 = 64;
/// The most items a `player.give` call gives at once.
pub const MAX_GIVE: u32 = 4096;
/// The longest answer or chosen block kept from a panel, in characters.
const MAX_ANSWER_LENGTH: usize = 256;

/// What waits for an answer to a rule panel of a rule.
#[derive(Clone, Debug)]
enum PanelState {
    /// The panel is open; its id is the one sent to the clients.
    Waiting { panel: u64 },
    /// The player answered, and the answer matched what the rule expected: the query is true
    /// until the rule's actions ran.
    Answered { value: String, matched: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AnswerKind {
    Text,
    Block,
    Continue,
}

/// A panel the players can answer, kept by its id.
struct ActivePanel {
    kind: AnswerKind,
    /// The rule and call site that asked for it, if a condition asked.
    source: Option<(String, u64)>,
    expected: String,
    allowed: Vec<String>,
}

/// The rules of the world at run time: the parsed programs, the edge state of each rule, the
/// open panels, and the last answers of the players.
#[derive(Default)]
pub struct RuleEngine {
    programs: Vec<(String, Option<Program>)>,
    was_true: HashMap<String, bool>,
    states: HashMap<(String, u64), PanelState>,
    active: HashMap<u64, ActivePanel>,
    next_panel: u64,
    next_run_tick: u64,
    last_text: String,
    last_block: String,
    logged: HashSet<String>,
    /// The rules whose actions only show a notification panel (`panel.small`, `panel.big`).
    notify_only: HashSet<String>,
    /// The tick from which each such rule shows its notification again while its condition
    /// stays true.
    notify_next: HashMap<String, u64>,
}

impl RuleEngine {
    /// Parses `rules` and starts a new rulebook: the panels open and the edge state are
    /// forgotten. A rule that does not parse is logged and skipped; the others run.
    pub fn set_rules(&mut self, rules: &[Rule]) {
        self.programs.clear();
        self.notify_only.clear();
        for rule in rules {
            let program = match parse(&rule.source) {
                Ok(program) => Some(program),
                Err(error) => {
                    log::warn!("Rule {:?} does not parse: {error}", rule.name);
                    None
                }
            };
            if let Some(program) = &program {
                let names = program.action_names();
                if !names.is_empty() && names.iter().all(|name| matches!(*name, "small" | "big")) {
                    self.notify_only.insert(rule.id.clone());
                }
            }
            self.programs.push((rule.id.clone(), program));
        }
        self.was_true.clear();
        self.states.clear();
        self.active.clear();
        self.logged.clear();
        self.notify_next.clear();
        self.next_run_tick = 0;
    }

    /// The rules that already fired and are still true, kept in `places.ron` as the checkpoint
    /// of the world. A rule that is not in it fires again on the next check.
    pub fn checkpoint(&self) -> HashMap<String, bool> {
        self.was_true
            .iter()
            .filter(|(_, fired)| **fired)
            .map(|(id, _)| (id.clone(), true))
            .collect()
    }

    /// Restores the checkpoint of the world: a rule that fired before is taken as true, so its
    /// actions wait until its condition turns false and then true again. Rules that no longer
    /// exist, or do not parse, keep no checkpoint.
    pub fn restore(&mut self, saved: &HashMap<String, bool>) {
        self.was_true.clear();
        for (id, program) in &self.programs {
            if program.is_some() && saved.get(id).copied().unwrap_or(false) {
                self.was_true.insert(id.clone(), true);
            }
        }
    }

    fn log_once(&mut self, rule_id: &str, message: &str) {
        let key = format!("{rule_id}\u{0}{message}");
        if self.logged.insert(key) {
            log::warn!("Rule {rule_id}: {message}");
        }
    }

    /// Opens a panel and sends it to every player. Only a panel that waits for an answer is
    /// kept in `active`.
    fn open_panel(
        &mut self,
        server: &mut RenetServer,
        kind: RulePanelKind,
        answer: AnswerKind,
        source: Option<(String, u64)>,
        expected: String,
        allowed: Vec<String>,
    ) -> u64 {
        self.next_panel += 1;
        let id = self.next_panel;
        if answer != AnswerKind::Continue || source.is_some() {
            self.active.insert(
                id,
                ActivePanel {
                    kind: answer,
                    source,
                    expected,
                    allowed,
                },
            );
        }
        let spec = RulePanelSpec {
            id,
            kind: kind.sanitized(),
        };
        server.broadcast_game_message(ServerToClientMessage::ShowRulePanel { panel: spec });
        id
    }

    /// The answer of a player to the panel `panel`. A wrong text or block answer closes the
    /// panel and lets the rule ask again at its next check; a right one makes the query true
    /// for the rule's actions. A large panel's button only closes it.
    pub fn respond(&mut self, panel: u64, response: RulePanelResponse, server: &mut RenetServer) {
        let Some(active) = self.active.get(&panel) else {
            return;
        };
        let matches_kind = matches!(
            (&active.kind, &response),
            (AnswerKind::Continue, RulePanelResponse::Continue)
                | (AnswerKind::Text, RulePanelResponse::Text(_))
                | (AnswerKind::Block, RulePanelResponse::Block(_))
        );
        if !matches_kind {
            return;
        }
        let Some(active) = self.active.remove(&panel) else {
            return;
        };
        if let Some((rule_id, site)) = active.source {
            let key = (rule_id, site);
            let answered = match (active.kind, response) {
                (AnswerKind::Text, RulePanelResponse::Text(answer)) => {
                    let answer: String = answer
                        .chars()
                        .filter(|c| *c == '\n' || *c == '\t' || !c.is_control())
                        .take(MAX_ANSWER_LENGTH)
                        .collect();
                    let answer = answer.trim().to_string();
                    let matched = !active.expected.trim().is_empty()
                        && answer.eq_ignore_ascii_case(active.expected.trim());
                    self.last_text = answer.clone();
                    Some((answer, matched))
                }
                (AnswerKind::Block, RulePanelResponse::Block(name)) => {
                    let name = name.trim().to_lowercase();
                    let known = shared::content::content().block_named(&name).is_some();
                    let matched = if active.allowed.is_empty() {
                        known
                    } else {
                        active.allowed.iter().any(|allowed| *allowed == name)
                    };
                    self.last_block = name.clone();
                    Some((name, matched))
                }
                (AnswerKind::Continue, RulePanelResponse::Continue) => None,
                _ => None,
            };
            match answered {
                Some((value, true)) => {
                    self.states.insert(
                        key,
                        PanelState::Answered {
                            value,
                            matched: true,
                        },
                    );
                }
                Some((_, false)) | None => {
                    self.states.remove(&key);
                }
            }
        }
        server.broadcast_game_message(ServerToClientMessage::CloseRulePanel { panel });
    }
}

/// Saves the rulebook sent by `player`: cleans the rules, parses them for the server, stores them
/// in `places.ron` (and so in an exported world template) and starts them afresh.
pub fn save_rules(world_map: &mut ServerWorldMap, player: PlayerId, rules: Vec<Rule>) {
    if !world_map.players.contains_key(&player) {
        return;
    }
    let rules = sanitize_rules(rules);
    world_map.rules.set_rules(&rules);
    world_map.places.rules = rules;
    world_map.places.rule_state.clear();
    world_map.places.save(world_map.saved.as_deref());
}

/// Runs the enabled rules of the world every second, in order. Called by `home_system`.
/// The edge state of the rules is saved in `places.ron` when it changes, as the checkpoint of
/// the world: coming back to a world does not fire the rules that already fired again.
pub fn run_rules(world_map: &mut ServerWorldMap, server: &mut RenetServer, tick: u64) {
    if tick < world_map.rules.next_run_tick {
        return;
    }
    // Nobody is in the world: its rules wait, and the rules that fired stay true. Otherwise a
    // rule that asks for a player would turn false when the last one leaves and fire again.
    if world_map.players.is_empty() {
        return;
    }
    let mut engine = std::mem::take(&mut world_map.rules);
    engine.next_run_tick = tick + RULE_PERIOD_TICKS;
    let mut changed = false;
    let enabled: HashSet<String> = world_map
        .places
        .rules
        .iter()
        .filter(|rule| rule.enabled)
        .map(|rule| rule.id.clone())
        .collect();
    let programs = std::mem::take(&mut engine.programs);
    for (rule_id, program) in &programs {
        if !enabled.contains(rule_id) {
            continue;
        }
        let Some(program) = program else {
            continue;
        };
        let checked = {
            let mut host = RuleHost {
                engine: &mut engine,
                world_map,
                server,
                rule_id: rule_id.clone(),
                tick,
            };
            program.check(&mut host).map_err(|error| error.to_string())
        };
        let condition = match checked {
            Ok(condition) => condition,
            Err(message) => {
                engine.log_once(rule_id, &message);
                false
            }
        };
        let was = engine.was_true.get(rule_id).copied().unwrap_or(false);
        changed |= was != condition;
        engine.was_true.insert(rule_id.clone(), condition);
        let notify_only = engine.notify_only.contains(rule_id);
        let repeat = notify_only
            && condition
            && was
            && tick >= engine.notify_next.get(rule_id).copied().unwrap_or(0);
        if (condition && !was) || repeat {
            let failed = {
                let mut host = RuleHost {
                    engine: &mut engine,
                    world_map,
                    server,
                    rule_id: rule_id.clone(),
                    tick,
                };
                program
                    .run_actions(&mut host)
                    .err()
                    .map(|error| error.to_string())
            };
            if let Some(message) = failed {
                engine.log_once(rule_id, &message);
            }
            if notify_only {
                engine
                    .notify_next
                    .insert(rule_id.clone(), tick + NOTIFY_REPEAT_TICKS);
            }
            // The answers the rule used are spent: a panel asks again the next time it is true
            engine.states.retain(|(id, _), _| id != rule_id);
        }
        if !condition {
            engine.notify_next.remove(rule_id);
        }
    }
    let checkpoint = engine.checkpoint();
    engine.programs = programs;
    world_map.rules = engine;
    if changed {
        world_map.places.rule_state = checkpoint;
        world_map.places.save(world_map.saved.as_deref());
    }
}

/// The game as a rule sees it: reads and changes go straight to the world map, and the panel
/// state to the rule engine.
struct RuleHost<'a> {
    engine: &'a mut RuleEngine,
    world_map: &'a mut ServerWorldMap,
    server: &'a mut RenetServer,
    rule_id: String,
    tick: u64,
}

impl RuleHost<'_> {
    fn chunk_loaded(&self, pos: IVec3) -> bool {
        self.world_map
            .chunks
            .is_chunk_loaded(global_block_to_chunk_pos(&pos))
    }

    fn put_block(&mut self, pos: IVec3, id: BlockId) -> Result<bool, String> {
        if !self.chunk_loaded(pos) {
            return Err(format!(
                "there is no loaded chunk at [{}, {}, {}]",
                pos.x, pos.y, pos.z
            ));
        }
        if self.world_map.chunks.get_block(pos).map(|block| block.id) == Some(id) {
            return Ok(false);
        }
        self.world_map
            .chunks
            .set_block(pos, BlockData::new(id, BlockDirection::Front));
        self.after_block_change(pos);
        Ok(true)
    }

    /// Takes the block at `pos` away: the cell becomes air again.
    fn clear_block(&mut self, pos: IVec3) -> Result<bool, String> {
        if !self.chunk_loaded(pos) {
            return Err(format!(
                "there is no loaded chunk at [{}, {}, {}]",
                pos.x, pos.y, pos.z
            ));
        }
        if self.world_map.chunks.get_block(pos).is_none() {
            return Ok(false);
        }
        self.world_map.chunks.remove_block(pos);
        self.after_block_change(pos);
        Ok(true)
    }

    /// Keeps the world, the places, the access marks and the decorations in step after the
    /// block at `pos` changed.
    fn after_block_change(&mut self, pos: IVec3) {
        self.world_map
            .dirty_chunks
            .insert(global_block_to_chunk_pos(&pos));
        self.world_map.chunks.access_mut().unmark_placed(pos);
        self.world_map.places.access.unmark_placed(pos);
        let id = self.world_map.chunks.get_block(pos).map(|block| block.id);
        let mut decor = false;
        if id != Some(BlockId::Sign) {
            decor |= self.world_map.places.signs.remove(&pos).is_some();
        }
        if id != Some(BlockId::Dummy) {
            decor |= self.world_map.places.dummies.remove(&pos).is_some();
        }
        decor |= self.world_map.places.displays.remove(&pos).is_some();
        decor |= self.world_map.places.banners.remove(&pos).is_some();
        if decor {
            self.world_map.places.save(self.world_map.saved.as_deref());
        }
        if decor {
            self.world_map.home.decorations_changed = true;
        }
    }

    fn panel_query(
        &mut self,
        site: u64,
        kind: AnswerKind,
        make_panel: impl FnOnce() -> RulePanelKind,
        expected: String,
        allowed: Vec<String>,
    ) -> Value {
        let key = (self.rule_id.clone(), site);
        if let Some(state) = self.engine.states.get(&key) {
            return match state {
                PanelState::Waiting { .. } => Value::Bool(false),
                PanelState::Answered { matched, .. } => Value::Bool(*matched),
            };
        }
        let panel = self.engine.open_panel(
            self.server,
            make_panel(),
            kind,
            Some(key.clone()),
            expected,
            allowed,
        );
        self.engine
            .states
            .insert(key, PanelState::Waiting { panel });
        Value::Bool(false)
    }
}

impl Host for RuleHost<'_> {
    fn query(&mut self, site: u64, name: &str, args: &[Value]) -> Result<Value, String> {
        match name {
            "blocks.count" => {
                let (from, to, wanted) = match args {
                    [from, to, wanted] => (ivec_of(from)?, ivec_of(to)?, text_of(wanted)?),
                    [ax, ay, az, bx, by, bz, wanted] => (
                        IVec3::new(integer_of(ax)?, integer_of(ay)?, integer_of(az)?),
                        IVec3::new(integer_of(bx)?, integer_of(by)?, integer_of(bz)?),
                        text_of(wanted)?,
                    ),
                    _ => {
                        return Err(
                            "blocks.count needs two cells and a block name ([from], [to], name or x1, y1, z1, x2, y2, z2, name)"
                                .into(),
                        )
                    }
                };
                let min = from.min(to);
                let max = from.max(to);
                let side = |a: i32, b: i32| (a - b).abs() as i64 + 1;
                if [side(min.x, max.x), side(min.y, max.y), side(min.z, max.z)]
                    .into_iter()
                    .any(|side| side > MAX_DESTROY_SIDE as i64)
                {
                    return Err(format!(
                        "blocks.count takes a range of at most {MAX_DESTROY_SIDE} blocks on each side"
                    ));
                }
                let wanted = wanted.trim().to_ascii_lowercase();
                let any = wanted.is_empty() || wanted == "any" || wanted == "*";
                let kind = if any {
                    None
                } else {
                    Some(
                        BlockId::from_name(&wanted)
                            .ok_or_else(|| format!("unknown block {wanted:?}"))?,
                    )
                };
                let mut count = 0usize;
                for x in min.x..=max.x {
                    for y in min.y..=max.y {
                        for z in min.z..=max.z {
                            let pos = IVec3::new(x, y, z);
                            let block = self.world_map.chunks.get_block(pos).map(|b| b.id);
                            let hit = match kind {
                                Some(id) => block == Some(id),
                                None => block.is_some(),
                            };
                            if hit {
                                count += 1;
                            }
                        }
                    }
                }
                Ok(Value::Number(count as f64))
            }
            "block.getid" => {
                let pos = coords_of(args)?;
                let block = self
                    .world_map
                    .chunks
                    .get_block(pos)
                    .map(|block| block.id.name().unwrap_or("air"))
                    .unwrap_or("air");
                Ok(Value::Text(block.to_string()))
            }
            "block.is" => {
                let (pos, wanted) = match args {
                    [pos, wanted] => (ivec_of(pos)?, text_of(wanted)?),
                    [x, y, z, wanted] => (
                        IVec3::new(integer_of(x)?, integer_of(y)?, integer_of(z)?),
                        text_of(wanted)?,
                    ),
                    _ => return Err("block.is needs a cell and a block name".into()),
                };
                let block = self
                    .world_map
                    .chunks
                    .get_block(pos)
                    .map(|block| block.id.name().unwrap_or("air"))
                    .unwrap_or("air");
                Ok(Value::Bool(block.eq_ignore_ascii_case(wanted.trim())))
            }
            "time.tick" => Ok(Value::Number(self.tick as f64)),
            "player.count" => Ok(Value::Number(self.world_map.players.len() as f64)),
            "player.inside" => {
                let (from, to) = match args {
                    [from, to] => (ivec_of(from)?, ivec_of(to)?),
                    [ax, ay, az, bx, by, bz] => (
                        IVec3::new(integer_of(ax)?, integer_of(ay)?, integer_of(az)?),
                        IVec3::new(integer_of(bx)?, integer_of(by)?, integer_of(bz)?),
                    ),
                    _ => {
                        return Err(
                            "player.inside needs two cells: [from], [to], or x1, y1, z1, x2, y2, z2"
                                .into(),
                        )
                    }
                };
                let min = from.min(to);
                let max = from.max(to);
                let inside = self.world_map.players.values().any(|player| {
                    let cell = IVec3::new(
                        player.position.x.floor() as i32,
                        player.position.y.floor() as i32,
                        player.position.z.floor() as i32,
                    );
                    min.x <= cell.x
                        && cell.x <= max.x
                        && min.y <= cell.y
                        && cell.y <= max.y
                        && min.z <= cell.z
                        && cell.z <= max.z
                });
                Ok(Value::Bool(inside))
            }
            "player.block_outside" => {
                // The blocks a player carries (not tools or other items) that are not in the list.
                let allowed: Vec<String> = match args {
                    [Value::List(items)] => items
                        .iter()
                        .map(|item| text_of(item).map(|name| name.trim().to_ascii_lowercase()))
                        .collect::<Result<Vec<_>, _>>()?,
                    [] => {
                        return Err(
                            "player.block_outside needs the allowed block names, as a list or arguments"
                                .into(),
                        )
                    }
                    many => many
                        .iter()
                        .map(|item| text_of(item).map(|name| name.trim().to_ascii_lowercase()))
                        .collect::<Result<Vec<_>, _>>()?,
                };
                for name in &allowed {
                    if BlockId::from_name(name).is_none() {
                        return Err(format!("unknown block {name:?}"));
                    }
                }
                let outside = self.world_map.players.values().any(|player| {
                    player.inventory.inner.values().any(|stack| {
                        stack.nb > 0
                            && matches!(&stack.item_type, ItemType::Block(id)
                                if !allowed.iter().any(|allowed| {
                                    id.name().is_some_and(|name| name.eq_ignore_ascii_case(allowed))
                                }))
                    })
                });
                Ok(Value::Bool(outside))
            }
            "player.holds" => {
                let item_name = args
                    .first()
                    .and_then(Value::as_text)
                    .ok_or("player.holds needs an item name")?;
                let item = ItemId::from_name(item_name.trim())
                    .ok_or_else(|| format!("unknown item {item_name:?}"))?;
                let only = match args.get(1) {
                    None => None,
                    Some(value) => Some(text_of(value)?),
                };
                let holds = self.world_map.players.values().any(|player| {
                    only.as_deref()
                        .is_none_or(|name| player.name.eq_ignore_ascii_case(name.trim()))
                        && player
                            .inventory
                            .inner
                            .values()
                            .any(|stack| stack.item_id == item && stack.nb > 0)
                });
                Ok(Value::Bool(holds))
            }
            "mob.count" => {
                let wanted = match args.first() {
                    None => None,
                    Some(value) => {
                        let name = text_of(value)?;
                        if name.is_empty() {
                            None
                        } else {
                            let kind = MobKind::named(name.trim())
                                .ok_or_else(|| format!("unknown mob {name:?}"))?;
                            Some(kind)
                        }
                    }
                };
                let count = self
                    .world_map
                    .mobs
                    .values()
                    .filter(|mob| {
                        wanted.is_none_or(|kind| mob.kind == kind) && !mob.kind.is_projectile()
                    })
                    .count();
                Ok(Value::Number(count as f64))
            }
            "player.answer" => Ok(Value::Text(self.engine.last_text.clone())),
            "player.chosen" => Ok(Value::Text(self.engine.last_block.clone())),
            "panel.input" => {
                let options = options_of(args.first())?;
                let expected = args.get(1).map(text_of).transpose()?.unwrap_or_default();
                let title = option_texts(&options, "title");
                let body = option_texts(&options, "body");
                let submit = option_texts(&options, "submit");
                Ok(self.panel_query(
                    site,
                    AnswerKind::Text,
                    || RulePanelKind::AskText {
                        title,
                        body,
                        submit,
                    },
                    expected,
                    Vec::new(),
                ))
            }
            "panel.choose_block" => {
                let options = options_of(args.first())?;
                let allowed: Vec<String> = match args.get(1) {
                    None => Vec::new(),
                    Some(value) => match value {
                        Value::List(items) => items
                            .iter()
                            .map(|item| text_of(item).map(|name| name.trim().to_lowercase()))
                            .collect::<Result<Vec<_>, _>>()?,
                        Value::Text(name) if name.trim().is_empty() => Vec::new(),
                        other => vec![text_of(other)?.trim().to_lowercase()],
                    },
                };
                let title = option_texts(&options, "title");
                let body = option_texts(&options, "body");
                // The `choices` option shows other blocks than the ones accepted: a quiz.
                let shown: Vec<String> = match options.get("choices") {
                    Some(Value::List(items)) => items
                        .iter()
                        .map(|item| text_of(item).map(|name| name.trim().to_lowercase()))
                        .collect::<Result<Vec<_>, _>>()?,
                    Some(Value::Text(name)) if !name.trim().is_empty() => {
                        vec![name.trim().to_lowercase()]
                    }
                    _ => allowed.clone(),
                };
                Ok(self.panel_query(
                    site,
                    AnswerKind::Block,
                    || RulePanelKind::ChooseBlock {
                        title,
                        body,
                        blocks: shown,
                    },
                    String::new(),
                    allowed,
                ))
            }
            other => Err(format!("unknown query {other:?}")),
        }
    }

    fn action(&mut self, site: u64, name: &str, args: &[Value]) -> Result<(), String> {
        match name {
            "block.put" | "block.set" => {
                let (pos, block_name) = match args {
                    [pos, block] => (ivec_of(pos)?, text_of(block)?),
                    [x, y, z, block] => (
                        IVec3::new(integer_of(x)?, integer_of(y)?, integer_of(z)?),
                        text_of(block)?,
                    ),
                    _ => return Err(format!("{name} needs a cell and a block name")),
                };
                let name = block_name.trim().to_ascii_lowercase();
                if name == "air" || name == "empty" {
                    let changed = self.clear_block(pos)?;
                    if changed {
                        self.world_map.places.save(self.world_map.saved.as_deref());
                    }
                    return Ok(());
                }
                let id = BlockId::from_name(&name)
                    .ok_or_else(|| format!("unknown block {block_name:?}"))?;
                let changed = self.put_block(pos, id)?;
                if changed {
                    self.world_map.places.save(self.world_map.saved.as_deref());
                }
                Ok(())
            }
            "block.destroy" => {
                let (from, to) = range_of(args)?;
                let side = |a: i32, b: i32| (a - b).abs() as i64 + 1;
                let volume = side(from.x, to.x) * side(from.y, to.y) * side(from.z, to.z);
                let limit = (MAX_DESTROY_SIDE as i64).pow(3);
                if volume > limit {
                    return Err(format!(
                        "the range has {volume} blocks: at most {MAX_DESTROY_SIDE} on each side"
                    ));
                }
                let min = from.min(to);
                let max = from.max(to);
                let mut changed = false;
                for x in min.x..=max.x {
                    for y in min.y..=max.y {
                        for z in min.z..=max.z {
                            let pos = IVec3::new(x, y, z);
                            let present = self.world_map.chunks.get_block(pos).is_some();
                            if present {
                                changed |= self.clear_block(pos)?;
                            }
                        }
                    }
                }
                if changed {
                    self.world_map.places.save(self.world_map.saved.as_deref());
                }
                Ok(())
            }
            "dummy.spawn" => {
                let (pos, skin, animation, texts) = match args {
                    [pos, skin, animation, texts] => (
                        ivec_of(pos)?,
                        text_of(skin)?,
                        text_of(animation)?,
                        texts_of(texts)?,
                    ),
                    [x, y, z, skin, animation, texts] => (
                        IVec3::new(integer_of(x)?, integer_of(y)?, integer_of(z)?),
                        text_of(skin)?,
                        text_of(animation)?,
                        texts_of(texts)?,
                    ),
                    _ => {
                        return Err(
                            "dummy.spawn needs a cell, a skin name, an animation and texts".into(),
                        )
                    }
                };
                let animation = DummyAnimation::ALL
                    .into_iter()
                    .find(|known| known.key().eq_ignore_ascii_case(animation.trim()))
                    .unwrap_or(DummyAnimation::Idle);
                self.put_block(pos, BlockId::Dummy)?;
                let data = DummyData {
                    skin: PlayerSkin::BuiltIn(skin.trim().to_string()).validated(),
                    animation,
                    texts: clean_texts(texts).into_iter().collect(),
                    locked: true,
                }
                .sanitized();
                self.world_map.places.dummies.insert(pos, data);
                self.world_map.places.save(self.world_map.saved.as_deref());
                self.world_map.home.decorations_changed = true;
                Ok(())
            }
            "mob.spawn" => {
                let (kind_name, pos) = match args {
                    [kind, pos] => (text_of(kind)?, ivec_of(pos)?),
                    [kind, x, y, z] => (
                        text_of(kind)?,
                        IVec3::new(integer_of(x)?, integer_of(y)?, integer_of(z)?),
                    ),
                    _ => return Err("mob.spawn needs a mob kind and a cell".into()),
                };
                let kind = MobKind::named(kind_name.trim())
                    .ok_or_else(|| format!("unknown mob {kind_name:?}"))?;
                let size = kind.size();
                let centre = Vec3::new(
                    pos.x as f32 + 0.5,
                    pos.y as f32 + size.y / 2.0 + 0.01,
                    pos.z as f32 + 0.5,
                );
                add_mob(
                    &mut self.world_map.mobs,
                    &mut self.world_map.changed_mobs,
                    ServerMob::new(kind, centre),
                );
                Ok(())
            }
            "player.give" => {
                let item_name = args
                    .first()
                    .and_then(Value::as_text)
                    .ok_or("player.give needs an item name")?;
                let item = ItemId::from_name(item_name.trim())
                    .ok_or_else(|| format!("unknown item {item_name:?}"))?;
                let count = match args.get(1) {
                    None => 1,
                    Some(value) => integer_of(value)?.clamp(1, MAX_GIVE as i32) as u32,
                };
                let only = match args.get(2) {
                    None => None,
                    Some(value) => Some(text_of(value)?),
                };
                let max_stack = item.get_max_stack().max(1);
                let ServerWorldMap {
                    players,
                    dropped_items,
                    ..
                } = &mut *self.world_map;
                for player in players.values_mut() {
                    if only
                        .as_deref()
                        .is_some_and(|name| !player.name.eq_ignore_ascii_case(name.trim()))
                    {
                        continue;
                    }
                    let mut left = count;
                    while left > 0 {
                        let nb = left.min(max_stack);
                        let stack = ItemStack {
                            item_id: item,
                            item_type: item.get_default_type(),
                            nb,
                        };
                        let lost = player.inventory.add_item_to_inventory(stack);
                        left -= nb;
                        if lost > 0 {
                            let stack = ItemStack {
                                item_id: item,
                                item_type: item.get_default_type(),
                                nb: lost,
                            };
                            dropped_items.drop_from_player(stack, player);
                        }
                    }
                }
                Ok(())
            }
            "panel.small" => {
                let texts = match args.first() {
                    Some(value) => texts_of(value)?,
                    None => return Err("panel.small needs a text".into()),
                };
                let seconds = match args.get(1) {
                    Some(value) => value.as_number().unwrap_or(5.0) as f32,
                    None => 5.0,
                };
                self.engine.open_panel(
                    self.server,
                    RulePanelKind::Small { texts, seconds },
                    AnswerKind::Continue,
                    None,
                    String::new(),
                    Vec::new(),
                );
                Ok(())
            }
            "panel.big" => {
                let Some(args) = args.get(0..3) else {
                    return Err("panel.big needs a title, a body and a button".into());
                };
                self.engine.open_panel(
                    self.server,
                    RulePanelKind::Big {
                        title: texts_of(&args[0])?,
                        body: texts_of(&args[1])?,
                        button: texts_of(&args[2])?,
                    },
                    AnswerKind::Continue,
                    None,
                    String::new(),
                    Vec::new(),
                );
                Ok(())
            }
            other => Err(format!("unknown action {other:?} at call {site}")),
        }
    }
}

fn integer_of(value: &Value) -> Result<i32, String> {
    value
        .as_i32()
        .ok_or_else(|| format!("expected a whole number, not {value}"))
}

fn text_of(value: &Value) -> Result<String, String> {
    value
        .as_text()
        .map(str::to_string)
        .ok_or_else(|| format!("expected a text, not {value}"))
}

/// A cell from `[x, y, z]` or `{x: .., y: .., z: ..}`.
fn ivec_of(value: &Value) -> Result<IVec3, String> {
    match value {
        Value::List(items) if items.len() == 3 => Ok(IVec3::new(
            integer_of(&items[0])?,
            integer_of(&items[1])?,
            integer_of(&items[2])?,
        )),
        Value::Map(entries) => {
            let axis = |name: &str| {
                entries
                    .get(name)
                    .ok_or_else(|| format!("the cell has no {name}"))
                    .and_then(integer_of)
            };
            Ok(IVec3::new(axis("x")?, axis("y")?, axis("z")?))
        }
        other => Err(format!("expected a cell as [x, y, z], not {other}")),
    }
}

fn coords_of(args: &[Value]) -> Result<IVec3, String> {
    match args {
        [pos] => ivec_of(pos),
        [x, y, z] => Ok(IVec3::new(integer_of(x)?, integer_of(y)?, integer_of(z)?)),
        _ => Err("expected a cell: [x, y, z] or x, y, z".into()),
    }
}

/// Two cells of `block.destroy`: `[from], [to]`, or six whole numbers.
fn range_of(args: &[Value]) -> Result<(IVec3, IVec3), String> {
    match args {
        [from, to] => Ok((ivec_of(from)?, ivec_of(to)?)),
        [ax, ay, az, bx, by, bz] => Ok((
            IVec3::new(integer_of(ax)?, integer_of(ay)?, integer_of(az)?),
            IVec3::new(integer_of(bx)?, integer_of(by)?, integer_of(bz)?),
        )),
        _ => Err("block.destroy needs two cells: [from], [to], or x1, y1, z1, x2, y2, z2".into()),
    }
}

/// Texts of a panel from one text (English only) or a map of languages.
fn texts_of(value: &Value) -> Result<PanelTexts, String> {
    match value {
        Value::Text(text) => Ok(BTreeMap::from([("en".to_string(), text.clone())])),
        Value::Map(entries) => {
            let mut texts = PanelTexts::new();
            for (language, value) in entries {
                let text = text_of(value)?;
                texts.insert(language.clone(), text);
            }
            Ok(texts)
        }
        other => Err(format!(
            "expected a text or a map of languages, not {other}"
        )),
    }
}

/// The map of options of `panel.input` and `panel.choose_block`: `title`, `body`, `submit`.
fn options_of(value: Option<&Value>) -> Result<BTreeMap<String, Value>, String> {
    match value {
        Some(Value::Map(entries)) => Ok(entries.clone()),
        Some(other) => Err(format!("expected options as {{...}}, not {other}")),
        None => Ok(BTreeMap::new()),
    }
}

fn option_texts(options: &BTreeMap<String, Value>, key: &str) -> PanelTexts {
    options
        .get(key)
        .and_then(|value| texts_of(value).ok())
        .unwrap_or_default()
}
