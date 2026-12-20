//! The tape of the replays: what this client drew, frame by frame, kept for `KEEP_SECONDS`.
//!
//! A replay is faithful by construction rather than by a list of what to sample. Each frame
//! keeps:
//!
//! - the messages of the world the client applied in it, in order: a replay applies them again,
//!   through the same code (`network::world::update_world_from_network`), so that whatever the
//!   game draws of them is drawn again, a projectile, a roll, the item in a hand, a blow or a
//!   death alike. `role` says of every message of the protocol whether it is of the world;
//! - the tick the others were drawn at (`RemoteClock::render_tick`), which a replay draws them
//!   at again: between the same states, at the same place;
//! - the blocks and the cracks its map changed (`ChunkMap::keep_journal`), each with what was
//!   there before and after, whoever changed them: the server, or this client's prediction;
//! - the player of this client as its own screen drew it (`OwnSeen`): it is drawn by its
//!   prediction, ahead of what the server sends of it. A replay draws it as another player
//!   (`DOUBLE`), whose eyes the camera may look through.
//!
//! What the frames dropped from the tape did is kept in a state of the world as the messages tell
//! it (`Replica`), which a replay starts from (`Replica::opening`), as a client that joined then
//! would.

use std::collections::{BTreeMap, HashMap, VecDeque};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use shared::features::FeatureCodec;
use shared::messages::mob::{MobStates, MobUpdateEvent};
use shared::messages::vehicle::{VehicleMotion, VehicleMotions, VehicleNews, VehicleView};
use shared::messages::{
    DroppedItemState, DroppedItemsUpdate, FeatureMessage, InteractMark, ItemRemoval, LooksView,
    PlayerId, PlayerMotion, PlayerSnapshot, PlayerSpawnEvent, PlayerStateView, PortalFilm,
    PrimedTntView, SceneryChange, SceneryLabel, ServerToClientMessage, WorldUpdate,
};
use shared::trains::TrainMsg;
use shared::vehicles::VehicleId;
use shared::world::disasters::net::{DisasterMsg, DISASTERS_FEATURE};
use shared::world::disasters::DisasterId;
use shared::world::giants::Quake;
use shared::world::power::{PowerMsg, POWER_FEATURE};
use shared::world::track::TrackMsg;
use shared::world::{
    BlockData, Crack, DroppedItemId, EtherColumn, MobId, MobTarget, Mover, MoverId, MoversMessage,
    Portal, RemovedChunk, Zipline,
};

use super::hands::HandSeen;
use crate::player::model::Pose;

/// How long the tape keeps what the client drew, in seconds: a replay of a round reaches a
/// minute back at most (`server::mods`, `REPLAY_REACH`).
pub const KEEP_SECONDS: f64 = 75.0;

/// The most frames the tape keeps, whatever their times.
pub const MOST_FRAMES: usize = 20_000;

/// The most chunks unloaded the tape keeps, the last ones: those of a game around its players,
/// not all those a long flight leaves behind.
const MOST_UNLOADED: usize = 2_048;

/// The shortest frames the tape keeps apart, in seconds: those of a screen faster than 250
/// frames a second in which nothing came are left out.
const SHORTEST_FRAME: f64 = 0.004;

/// The longest a frame lasts in a replay, in seconds: a game that froze is not frozen again.
const LONGEST_FRAME: f64 = 0.25;

/// How long before the window the frames of a reel start, in seconds: what its first picture
/// still shows of the moments before began after that, the smoke of a blast at the longest
/// (`world::tnt`).
pub const LEAD_SECONDS: f64 = 2.0;

/// How long before the window the frames of a reel start at the latest, in seconds: what its first
/// picture shows of the players having only moved began after that (`player::dust`,
/// `player::trails`).
const LEAD_QUIET: f64 = 0.75;

/// Since how long before the window came the states its first picture is drawn between, in seconds
/// (`RemoteClock::interpolation_delay_secs`, 120 ms at most).
pub const LEAD_NEAR: f64 = 0.2;

/// How far past the last tick told, in ticks, a window may end and be over as it is asked for, the
/// last states late or lost: one that goes on (`Ctx::replay`, its tail) does for a second or so.
const OVER_AS_ASKED: u64 = shared::REALTIME_TICKS_PER_SECOND / 2;

/// The id the player of this client is drawn with in a replay, as another player: its own id is
/// the one of the player it plays.
pub const DOUBLE: PlayerId = PlayerId::MAX - 7;

/// A cell of the map of the client that changed, with what was there before and after.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change<T> {
    pub at: IVec3,
    pub before: Option<T>,
    pub after: Option<T>,
}

/// What the map of the client changed in a frame: its blocks, in the order they changed, then
/// the cracks of those mined, each cell once, then the chunks it unloaded.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapChanges {
    pub blocks: Vec<Change<BlockData>>,
    pub cracks: Vec<Change<Crack>>,
    pub unloaded: Vec<Unloaded>,
}

/// A chunk the map unloaded, and the chunk of the map in its place, if one came since, which a
/// replay that takes the map back keeps here to lay it again (`Playing::turn_the_map`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unloaded {
    pub removed: RemovedChunk,
    pub since: Option<RemovedChunk>,
}

/// How a player stood in a frame: the limbs of its model, the height its stance lowered its body
/// to, as a share of its own (`PlayerBody`), and the way its gravity turned it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stood {
    pub pose: Pose,
    pub lowered: f32,
    pub turn: Quat,
}

impl Stood {
    /// Between this and how it stood in the next frame, `to`, `t` of the way.
    fn mix(&self, to: &Self, t: f32) -> Self {
        Self {
            pose: self.pose.mix(&to.pose, t),
            lowered: self.lowered.lerp(to.lowered, t),
            turn: self.turn.slerp(to.turn, t),
        }
    }
}

/// The player of this client as its screen drew it in a frame: its motion, where its body was
/// drawn and the way it looked, its eyes, as the camera was when it looked out of them, the field
/// of view then, the seconds since it was hurt, while its screen is red of it, the frost over its
/// screen and the flash of its ice (`FrostOnScreen`), whether the flames of its own fire were on it,
/// and the hands of its view model; none of those when the camera was out of its eyes, which then
/// drew no hands.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct OwnSeen {
    pub motion: PlayerMotion,
    pub position: Vec3,
    pub look: Quat,
    pub eye: Transform,
    pub fov: f32,
    pub hurt: Option<f32>,
    pub frost: [f32; 2],
    pub burns: bool,
    pub hands: Option<[Option<HandSeen>; 2]>,
}

/// What the client drew in one of its frames: when, in seconds of its clock; the server's tick
/// it was at (the last one a message told); the tick the others were drawn at, once the clock of
/// the server is known, and the one the movers were, which go with its own player's; the time of
/// the day; the messages of the world in the order it applied them; what its map changed; its
/// own player; and how each player stood, its limbs where its walk, its blows and its turns had
/// brought them.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Frame {
    pub at: f64,
    pub tick: u64,
    pub drawn: Option<f64>,
    pub movers: Option<f64>,
    pub time: u64,
    pub messages: Vec<ServerToClientMessage>,
    pub map: MapChanges,
    pub own: Option<OwnSeen>,
    pub stood: Vec<(PlayerId, Stood)>,
}

impl Frame {
    /// Whether nothing but the places of the players, of the items and of the vehicles changed in it.
    fn only_moves(&self) -> bool {
        use ServerToClientMessage as M;
        let moves = |message: &M| {
            matches!(
                message,
                M::PlayerSnapshot(_) | M::ItemMotions(_) | M::VehicleMotions(_)
            )
        };
        self.map == MapChanges::default() && self.messages.iter().all(moves)
    }
}

/// What a message of the server is to a replay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// It tells how something of the world is: `Replica` keeps the last word on it.
    State,
    /// It tells what happened at a moment: a sound, a blast, a blow.
    Event,
    /// It changes the map, whose changes the tape keeps as the map made them.
    Map,
    /// It is of the player of this client or of its screen, not of the world: it is not
    /// replayed, and what comes while a replay plays is applied at once.
    Screen,
    /// The time of the day, which the tape keeps in each frame (`Frame::time`).
    Time,
}

/// What `message` is to a replay. Every message is named: a new one does not build until it is
/// told whether a replay shows it.
pub fn role(message: &ServerToClientMessage) -> Role {
    use ServerToClientMessage as M;
    match message {
        M::PlayerSpawn(_)
        | M::PlayerState(_)
        | M::PlayerSnapshot(_)
        | M::PlayerLeft(_)
        | M::PlayerTeams(_)
        | M::PlayerLooks(_)
        | M::MobUpdate(_)
        | M::MobStates(_)
        | M::MobMotions(_)
        | M::MobRemoved(..)
        | M::MobSlain(_)
        | M::MobOutOfView(_)
        | M::DroppedItems(_)
        | M::ItemMotions(_)
        | M::PrimedTnts(_)
        | M::ChestLids(_)
        | M::PortalUpdates(_)
        | M::Ziplines(_)
        | M::EtherColumns(_)
        | M::Decorations(_)
        | M::Scenery(_)
        | M::WeatherSet(_)
        | M::Vehicles(
            VehicleNews::Spawned(_) | VehicleNews::Blocks { .. } | VehicleNews::Removed(_),
        )
        | M::VehicleMotions(_) => Role::State,
        M::PlayerStruck(_)
        | M::PlayerSlain(_)
        | M::Blast { .. }
        | M::LightningStrike { .. }
        | M::PortalShot { .. }
        | M::PortalFarShot { .. }
        | M::SpellCast(_)
        | M::SpellImpact(_)
        | M::ModSound { .. }
        | M::ModSoundHere { .. }
        | M::Vehicles(VehicleNews::Crashed { .. }) => Role::Event,
        M::WorldUpdate(_)
        | M::BlockUpdates(_)
        | M::BlockCracks(_)
        | M::ChunkUnloads(_)
        | M::ChunksUnchanged(_) => Role::Map,
        M::TimeSet(_) | M::DayFrozen(_) => Role::Time,
        M::Feature(message) => feature_role(message),
        // the ghosts are recordings themselves, of another time
        M::GhostStart(_) | M::GhostFrames(_) | M::GhostStop(_) => Role::Screen,
        M::AuthRegisterResponse(_)
        | M::AuthChallenge { .. }
        | M::ChatMessage(_)
        | M::LinkedChat { .. }
        | M::SystemChat(_)
        | M::RetiredPlayerUpdate
        | M::RetiredDepthReached
        | M::Dismissed(_)
        | M::Transfer { .. }
        | M::TradeUpdate(_)
        | M::BossBar(_)
        | M::ModBossBar(_)
        | M::Victory
        | M::Progress { .. }
        | M::EditSign { .. }
        | M::Waypoints(_)
        | M::PaperMap { .. }
        | M::FramedMaps(_)
        | M::Content(_)
        | M::ModTitle { .. }
        | M::ModCommands(_)
        | M::Names(..)
        | M::ModSidebar { .. }
        | M::ModActionBar { .. }
        | M::WaitingRoom(_)
        | M::ModLook { .. }
        | M::SelectSlot(_)
        | M::BuildZones(_)
        | M::ItemCooldown { .. }
        | M::ModLangTitle { .. }
        | M::ModLangActionBar(_)
        | M::ModLangChat(_)
        | M::RoundIntro(_)
        | M::RoundHud(_)
        | M::RoundResults(_)
        | M::RoundSeries(_)
        | M::Party(_)
        | M::GameNight(_)
        | M::PlayerLevels(_)
        | M::Profile(_)
        | M::Workshop(_)
        | M::Figures(_)
        | M::Spectating(_)
        | M::CameraShot(_)
        | M::Shop(_)
        | M::GlyphLearned(_)
        | M::OwnInventory(_)
        | M::OwnVitals(_)
        | M::Replay(_)
        | M::PlanetClock(_)
        // told to the shooter alone
        | M::PortalFarOutcome { .. }
        | M::OpenDummy { .. }
        | M::OpenRules { .. }
        | M::ShowRulePanel { .. }
        | M::CloseRulePanel { .. } => Role::Screen,
    }
}

fn feature_role(message: &FeatureMessage) -> Role {
    let feature = message.feature.as_str();
    if feature == MoversMessage::FEATURE || feature == TrainMsg::FEATURE {
        return Role::State;
    }
    if feature == TrackMsg::FEATURE {
        return match TrackMsg::decode(message) {
            Ok(TrackMsg::All(_)) => Role::State,
            _ => Role::Screen,
        };
    }
    if feature == Quake::FEATURE {
        return Role::Event;
    }
    if feature == DISASTERS_FEATURE {
        return match DisasterMsg::decode(message) {
            Ok(DisasterMsg::Debris(_)) => Role::Event,
            Ok(_) => Role::State,
            Err(_) => Role::Screen,
        };
    }
    if feature == POWER_FEATURE {
        return match PowerMsg::decode(message) {
            Ok(PowerMsg::Lines(_)) => Role::State,
            Ok(PowerMsg::Arc { .. }) => Role::Event,
            Ok(
                PowerMsg::Reading(_)
                | PowerMsg::Probe { .. }
                | PowerMsg::ProbeShip(_)
                | PowerMsg::Ship(_),
            )
            | Err(_) => Role::Screen,
        };
    }
    // the photos, the agent, the tools of the builder
    Role::Screen
}

/// Whether a replay plays `message` again.
pub fn replayable(message: &ServerToClientMessage) -> bool {
    matches!(role(message), Role::State | Role::Event)
}

/// The server's tick a message is of, when it tells one.
pub fn tick_of(message: &ServerToClientMessage) -> Option<u64> {
    use ServerToClientMessage as M;
    match message {
        M::PlayerSnapshot(snapshot) => Some(snapshot.tick),
        M::MobStates(states) => Some(states.tick),
        M::MobMotions(motions) => Some(motions.tick),
        M::ItemMotions(motions) => Some(motions.tick),
        M::VehicleMotions(motions) => Some(motions.tick),
        M::DroppedItems(update) => Some(update.tick).filter(|&tick| tick > 0),
        _ => None,
    }
}

/// What a player is, as the messages told it: how it was announced, its view and where it was
/// last, at which tick.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SeenPlayer {
    pub spawn: Option<PlayerSpawnEvent>,
    pub view: Option<PlayerStateView>,
    pub motion: Option<(u64, PlayerMotion)>,
}

/// What the mods have the clients draw, as last told, but the players in ice (`frozen`, until
/// which tick each is).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SeenScenery {
    pub labels: BTreeMap<String, SceneryLabel>,
    pub films: BTreeMap<String, PortalFilm>,
    pub mobs: BTreeMap<MobId, InteractMark>,
    pub blocks: BTreeMap<[i32; 3], InteractMark>,
    pub frozen: BTreeMap<PlayerId, u64>,
}

impl SeenScenery {
    fn apply(&mut self, change: &SceneryChange, tick: u64) {
        fn set<K: Ord, V: Clone>(map: &mut BTreeMap<K, V>, key: K, value: &Option<V>) {
            match value {
                Some(value) => map.insert(key, value.clone()),
                None => map.remove(&key),
            };
        }
        match change {
            SceneryChange::Label { id, label } => set(&mut self.labels, id.clone(), label),
            SceneryChange::Film { id, film } => set(&mut self.films, id.clone(), film),
            SceneryChange::MobMark { mob, mark } => set(&mut self.mobs, *mob, mark),
            SceneryChange::BlockMark { pos, mark } => {
                set(&mut self.blocks, pos.to_array(), mark);
            }
            SceneryChange::Frozen { player, ms } => {
                let ticks = |ms: u32| u64::from(ms) * shared::REALTIME_TICKS_PER_SECOND / 1000;
                set(&mut self.frozen, *player, &ms.map(|ms| tick + ticks(ms)));
            }
        }
    }

    fn changes(&self, tick: u64) -> Vec<SceneryChange> {
        let labels = self.labels.iter().map(|(id, label)| SceneryChange::Label {
            id: id.clone(),
            label: Some(label.clone()),
        });
        let films = self.films.iter().map(|(id, film)| SceneryChange::Film {
            id: id.clone(),
            film: Some(film.clone()),
        });
        let mobs = self.mobs.iter().map(|(&mob, mark)| SceneryChange::MobMark {
            mob,
            mark: Some(mark.clone()),
        });
        let blocks = self
            .blocks
            .iter()
            .map(|(&pos, mark)| SceneryChange::BlockMark {
                pos: IVec3::from_array(pos),
                mark: Some(mark.clone()),
            });
        let frozen =
            self.frozen
                .iter()
                .filter(|(_, &until)| until > tick)
                .map(|(&player, &until)| SceneryChange::Frozen {
                    player,
                    ms: Some(((until - tick) * 1000 / shared::REALTIME_TICKS_PER_SECOND) as u32),
                });
        labels
            .chain(films)
            .chain(mobs)
            .chain(blocks)
            .chain(frozen)
            .collect()
    }
}

/// The world as the messages of the tape tell it at a moment: what a replay starts from, as a
/// client that joined then would be told it (`opening`).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Replica {
    pub players: BTreeMap<PlayerId, SeenPlayer>,
    pub teams: Vec<(PlayerId, String)>,
    pub looks: Vec<(PlayerId, LooksView)>,
    pub mobs: BTreeMap<MobId, (u64, shared::world::ServerMob)>,
    pub items: BTreeMap<DroppedItemId, (u64, DroppedItemState)>,
    pub tnts: Vec<PrimedTntView>,
    pub lids: Vec<IVec3>,
    pub portals: Vec<Portal>,
    pub ziplines: Vec<Zipline>,
    pub ether: Vec<EtherColumn>,
    pub decorations: shared::world::Decorations,
    pub scenery: SeenScenery,
    pub movers: BTreeMap<MoverId, Mover>,
    pub vehicles: BTreeMap<VehicleId, Box<VehicleView>>,
    pub vehicle_motions: BTreeMap<VehicleId, (u64, VehicleMotion)>,
    pub power_lines: Option<FeatureMessage>,
    pub tracks: Option<FeatureMessage>,
    /// The trains on them (`TrainMsg::All`).
    pub trains: Option<FeatureMessage>,
    pub weather: Option<shared::world::weather::WeatherKind>,
    /// What was told of each disaster that runs, the last word on the water of a tsunami alone.
    pub disasters: BTreeMap<DisasterId, Vec<DisasterMsg>>,
    pub tick: u64,
}

impl Replica {
    /// Takes `message` in, as the client applies it.
    pub fn apply(&mut self, message: &ServerToClientMessage) {
        use ServerToClientMessage as M;
        if let Some(tick) = tick_of(message) {
            self.tick = self.tick.max(tick);
        }
        match message {
            M::PlayerSpawn(spawn) => {
                let seen = self.players.entry(spawn.id).or_default();
                // a player announced twice keeps its first announcement, as the client does
                if seen.spawn.is_none() {
                    seen.spawn = Some(spawn.clone());
                }
            }
            M::PlayerState(view) => {
                self.players.entry(view.id).or_default().view = Some(view.clone());
            }
            M::PlayerSnapshot(snapshot) => {
                for motion in &snapshot.others {
                    let Some(seen) = self.players.get_mut(&motion.id) else {
                        continue;
                    };
                    if seen.spawn.is_none() {
                        continue;
                    }
                    if seen.motion.is_none_or(|(tick, _)| snapshot.tick > tick) {
                        seen.motion = Some((snapshot.tick, *motion));
                    }
                }
            }
            M::PlayerLeft(id) => {
                self.players.remove(id);
            }
            M::PlayerTeams(teams) => self.teams.clone_from(teams),
            M::PlayerLooks(looks) => self.looks.clone_from(looks),
            M::MobUpdate(MobUpdateEvent { id, mob }) => {
                self.mobs.insert(*id, (0, mob.clone()));
            }
            M::MobStates(states) => {
                for MobUpdateEvent { id, mob } in &states.mobs {
                    self.mobs.insert(*id, (states.tick, mob.clone()));
                }
            }
            // the mobs of a chunk that came
            M::WorldUpdate(update) => {
                for (id, mob) in &update.mobs {
                    self.mobs.insert(*id, (update.tick, mob.clone()));
                }
            }
            M::MobMotions(motions) => {
                for (id, position, rotation) in motions.iter() {
                    if let Some((told, mob)) = self.mobs.get_mut(&id) {
                        if motions.tick > *told {
                            *told = motions.tick;
                            mob.position = position;
                            mob.rotation = rotation;
                        }
                    }
                }
            }
            M::MobRemoved(id, _) | M::MobSlain(id) | M::MobOutOfView(id) => {
                self.mobs.remove(id);
            }
            M::DroppedItems(update) => {
                for (id, state) in &update.upserts {
                    self.items.insert(*id, (update.tick, state.clone()));
                }
                for (id, _) in &update.removals {
                    self.items.remove(id);
                }
            }
            M::ItemMotions(motions) => {
                for motion in &motions.items {
                    if let Some((told, item)) = self.items.get_mut(&motion.id) {
                        if motions.tick >= *told {
                            *told = motions.tick;
                            item.position = motion.position;
                            item.passes = motion.passes;
                        }
                    }
                }
            }
            M::PrimedTnts(tnts) => self.tnts.clone_from(tnts),
            M::ChestLids(lids) => self.lids.clone_from(lids),
            M::PortalUpdates(portals) => self.portals.clone_from(portals),
            M::Ziplines(lines) => self.ziplines.clone_from(lines),
            M::EtherColumns(columns) => self.ether.clone_from(columns),
            M::Decorations(decorations) => self.decorations = decorations.clone(),
            M::Scenery(changes) => {
                for change in changes {
                    self.scenery.apply(change, self.tick);
                }
            }
            M::WeatherSet(kind) => self.weather = Some(*kind),
            M::Vehicles(news) => self.apply_vehicle(news),
            M::VehicleMotions(motions) => {
                for motion in &motions.motions {
                    if self.vehicles.contains_key(&motion.id) {
                        self.vehicle_motions
                            .insert(motion.id, (motions.tick, *motion));
                    }
                }
            }
            M::Feature(message) => self.apply_feature(message),
            _ => {}
        }
    }

    fn apply_vehicle(&mut self, news: &VehicleNews) {
        match news {
            VehicleNews::Spawned(view) => {
                self.vehicle_motions.remove(&view.id);
                self.vehicles.insert(view.id, view.clone());
            }
            VehicleNews::Blocks { id, updates } => {
                if let Some(view) = self.vehicles.get_mut(id) {
                    let mut vehicle = view.as_ref().clone().vehicle();
                    vehicle.put_blocks(updates);
                    **view = VehicleView::of(*id, &vehicle);
                }
            }
            VehicleNews::Removed(id) => {
                self.vehicles.remove(id);
                self.vehicle_motions.remove(id);
            }
            VehicleNews::Crashed { .. } => {}
        }
    }

    fn apply_feature(&mut self, message: &FeatureMessage) {
        if let Ok(movers) = MoversMessage::decode(message) {
            let (set, gone) = match movers {
                MoversMessage::All(movers) => {
                    self.movers.clear();
                    (movers, Vec::new())
                }
                MoversMessage::Changed { set, gone } => (set, gone),
            };
            for mover in set {
                self.movers.insert(mover.id, mover);
            }
            for id in gone {
                self.movers.remove(&id);
            }
        } else if let Ok(PowerMsg::Lines(_)) = PowerMsg::decode(message) {
            self.power_lines = Some(message.clone());
        } else if message.feature == TrackMsg::FEATURE {
            self.tracks = Some(message.clone());
        } else if message.feature == TrainMsg::FEATURE {
            self.trains = Some(message.clone());
        } else if let Ok(disaster) = DisasterMsg::decode(message) {
            let id = match &disaster {
                DisasterMsg::Begin(spec) => spec.id,
                DisasterMsg::TsunamiBed { id, .. } => *id,
                DisasterMsg::TsunamiKeyframe { id, .. } => {
                    if let Some(told) = self.disasters.get_mut(id) {
                        told.retain(|m| !matches!(m, DisasterMsg::TsunamiKeyframe { .. }));
                    }
                    *id
                }
                DisasterMsg::End { id, .. } => {
                    self.disasters.remove(id);
                    return;
                }
                DisasterMsg::Debris(_) => return,
            };
            self.disasters.entry(id).or_default().push(disaster);
        }
    }

    /// The messages that tell a client with nothing of the world what this replica holds: its
    /// players announced where they last were, with their views and their motions, and all the
    /// rest as it was last told, what there is none of too. Each state goes with the tick it was
    /// told of: with a later one, those of the ticks between would be taken for late.
    pub fn opening(&self) -> Vec<ServerToClientMessage> {
        use ServerToClientMessage as M;
        let mut messages = Vec::new();
        let mut motions: BTreeMap<u64, Vec<PlayerMotion>> = BTreeMap::new();
        for seen in self.players.values() {
            let Some(spawn) = &seen.spawn else {
                continue;
            };
            let mut spawn = spawn.clone();
            if let Some((tick, motion)) = seen.motion {
                spawn.data.position = motion.position;
                spawn.data.camera_transform.rotation = motion.orientation.rotation();
                motions.entry(tick).or_default().push(motion);
            }
            messages.push(M::PlayerSpawn(spawn));
            if let Some(view) = &seen.view {
                messages.push(M::PlayerState(view.clone()));
            }
        }
        messages.push(M::PlayerTeams(self.teams.clone()));
        messages.push(M::PlayerLooks(self.looks.clone()));
        messages.extend(motions.into_iter().map(|(tick, others)| {
            M::PlayerSnapshot(PlayerSnapshot {
                tick,
                own: None,
                others,
            })
        }));
        let mut mobs: BTreeMap<u64, Vec<MobUpdateEvent>> = BTreeMap::new();
        for (&id, (tick, mob)) in &self.mobs {
            let mob = mob.clone();
            mobs.entry(*tick)
                .or_default()
                .push(MobUpdateEvent { id, mob });
        }
        let states = |(tick, mobs)| M::MobStates(MobStates { tick, mobs });
        messages.extend(mobs.into_iter().map(states));
        let mut items: BTreeMap<u64, Vec<(DroppedItemId, DroppedItemState)>> = BTreeMap::new();
        for (&id, (tick, item)) in &self.items {
            items.entry(*tick).or_default().push((id, item.clone()));
        }
        messages.extend(items.into_iter().map(|(tick, upserts)| {
            M::DroppedItems(DroppedItemsUpdate {
                tick,
                upserts,
                removals: Vec::new(),
            })
        }));
        messages.push(M::PrimedTnts(self.tnts.clone()));
        messages.push(M::ChestLids(self.lids.clone()));
        messages.push(M::PortalUpdates(self.portals.clone()));
        messages.push(M::Ziplines(self.ziplines.clone()));
        messages.push(M::EtherColumns(self.ether.clone()));
        messages.push(M::Decorations(self.decorations.clone()));
        messages.push(M::Scenery(self.scenery.changes(self.tick)));
        for view in self.vehicles.values() {
            messages.push(M::Vehicles(VehicleNews::Spawned(view.clone())));
        }
        let mut motions: BTreeMap<u64, Vec<VehicleMotion>> = BTreeMap::new();
        for &(tick, motion) in self.vehicle_motions.values() {
            motions.entry(tick).or_default().push(motion);
        }
        let moved = |(tick, motions)| M::VehicleMotions(VehicleMotions { tick, motions });
        messages.extend(motions.into_iter().map(moved));
        messages.extend(self.weather.map(M::WeatherSet));
        let movers = MoversMessage::All(self.movers.values().cloned().collect());
        let disasters = self.disasters.values().flatten().map(FeatureCodec::encode);
        messages.extend(
            std::iter::once(movers.encode())
                .chain(disasters)
                .filter_map(Result::ok)
                .chain(self.power_lines.clone())
                .chain(self.tracks.clone())
                .chain(self.trains.clone())
                .map(M::Feature),
        );
        messages
    }
}

/// The tape: the frames of the last `KEEP_SECONDS`, the state of the world before the first of
/// them (`base`), and the messages of the frame being drawn.
#[derive(Debug, Default)]
pub struct Tape {
    /// The player of this client, once the server named it.
    pub own: Option<PlayerId>,
    base: Replica,
    frames: VecDeque<Frame>,
    /// How many chunks unloaded the frames hold.
    unloaded: usize,
    pending: Vec<ServerToClientMessage>,
    /// The last tick of the server a message told.
    tick: u64,
    /// The view of the player of this client last kept.
    view: Option<PlayerStateView>,
    /// The last window asked for a replay (its last tick), and when its request came, in seconds
    /// of the clock of the frames (`Frame::at`), once its frame ended.
    asked: Option<(u64, Option<f64>)>,
}

impl Tape {
    /// The last tick of the server a message told.
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// The frames kept.
    #[cfg(test)]
    pub fn frames(&self) -> &VecDeque<Frame> {
        &self.frames
    }

    /// Keeps the world as the server told it to the player `own` as it let it in: the `players`
    /// already there, which no message announces again, and the `weather`.
    pub fn start_from(
        &mut self,
        own: PlayerId,
        players: &[PlayerSpawnEvent],
        weather: shared::world::weather::WeatherKind,
    ) {
        self.own = Some(own);
        for player in players {
            self.record(&ServerToClientMessage::PlayerSpawn(player.clone()));
        }
        self.record(&ServerToClientMessage::WeatherSet(weather));
    }

    /// Starts the tape anew from the world `base` tells: after a replay, nothing was kept of
    /// what came meanwhile.
    pub fn restart(&mut self, base: Replica) {
        self.frames.clear();
        self.unloaded = 0;
        self.pending.clear();
        self.view = None;
        self.asked = None;
        self.tick = self.tick.max(base.tick);
        self.base = base;
    }

    /// Keeps `message`, which the client applies now, if a replay plays it again.
    pub fn record(&mut self, message: &ServerToClientMessage) {
        use ServerToClientMessage as M;
        if let Some(tick) = tick_of(message) {
            self.tick = self.tick.max(tick);
        }
        match message {
            // the mobs of a chunk that came, without its blocks: the map keeps those
            M::WorldUpdate(update) => self.pending.extend(mobs_of(update)),
            // its own state, which the client predicts, is kept by `end_frame`
            M::PlayerSnapshot(snapshot) => {
                if !snapshot.others.is_empty() {
                    self.pending.push(M::PlayerSnapshot(PlayerSnapshot {
                        own: None,
                        ..snapshot.clone()
                    }));
                }
            }
            // and so is its view (`record_view`)
            M::PlayerState(view) if Some(view.id) == self.own => {}
            M::Replay(Some(view)) if self.asked.is_none_or(|(to, _)| to != view.to) => {
                self.asked = Some((view.to, None));
            }
            message if replayable(message) => self.pending.push(message.clone()),
            _ => {}
        }
    }

    /// Keeps the player of this client as its own screen shows it, its health and what it holds
    /// and wears, when that changed.
    pub fn record_view(&mut self, view: PlayerStateView) {
        if self.view.as_ref() != Some(&view) {
            self.pending
                .push(ServerToClientMessage::PlayerState(view.clone()));
            self.view = Some(view);
        }
    }

    /// Ends the frame: `frame` as it was drawn, with the messages kept since the one before.
    pub fn end_frame(&mut self, frame: Frame) {
        let frame = Frame {
            tick: self.tick,
            messages: std::mem::take(&mut self.pending),
            ..frame
        };
        if let Some((_, at @ None)) = &mut self.asked {
            *at = Some(frame.at);
        }
        let quiet = frame.messages.is_empty() && frame.map == MapChanges::default();
        if let Some(last) = self.frames.back_mut().filter(|_| quiet) {
            // of two frames of one moment, the picture is the second one: what the tape leaves
            // out, a state of this client's player alone, may have moved the time drawn
            if frame.at == last.at {
                *last = Frame {
                    messages: std::mem::take(&mut last.messages),
                    map: std::mem::take(&mut last.map),
                    ..frame
                };
                return;
            }
            if frame.at - last.at < SHORTEST_FRAME {
                return;
            }
        }
        let oldest = frame.at - KEEP_SECONDS;
        self.unloaded += frame.map.unloaded.len();
        self.frames.push_back(frame);
        while self.unloaded > MOST_UNLOADED {
            let mut holding = self.frames.iter_mut().map(|frame| &mut frame.map.unloaded);
            let Some(oldest) = holding.find(|unloaded| !unloaded.is_empty()) else {
                break;
            };
            self.unloaded -= std::mem::take(oldest).len();
        }
        while self.frames.len() > MOST_FRAMES
            || self.frames.front().is_some_and(|first| first.at < oldest)
        {
            let Some(old) = self.frames.pop_front() else {
                break;
            };
            self.unloaded -= old.map.unloaded.len();
            for message in &old.messages {
                self.base.apply(message);
            }
        }
    }

    /// The replay of the server's ticks `from` to `to`, with what it starts from and what the
    /// world is once the tape is done; from the first frame kept when the tape starts after
    /// `from`, and none when it holds nothing of the window.
    ///
    /// The messages sent reliably tell no tick. Those a round sends as its window ends (its
    /// players put back, whole again) come with the request of its replay, and may come a frame
    /// before the states of their tick: a window over as it was asked for ends before the frame
    /// of the request.
    pub fn reel(&self, from: u64, to: u64) -> Option<Reel> {
        let own = self.own?;
        let start = self.frames.iter().position(|frame| frame.tick >= from)?;
        let mut end = self.frames.iter().rposition(|frame| frame.tick <= to)? + 1;
        if let Some((_, Some(asked))) = self.asked.filter(|(window, _)| *window == to) {
            let before = self.frames.partition_point(|frame| frame.at < asked);
            let over = |frame: &Frame| to < frame.tick + OVER_AS_ASKED;
            if before > start && self.frames.get(before).is_some_and(over) {
                end = end.min(before);
            }
        }
        if start >= end {
            return None;
        }
        let lead_at = self.frames[start].at - LEAD_SECONDS;
        // from the first of them that began something: none waits for nothing
        let quiet = self.frames[start].at - LEAD_QUIET;
        let lead = (self.frames.iter())
            .position(|frame| frame.at >= quiet || frame.at >= lead_at && !frame.only_moves())?;
        let mut opening = self.base.clone();
        for message in self.frames.iter().take(lead).flat_map(|f| &f.messages) {
            opening.apply(message);
        }
        let mut closing = opening.clone();
        let mut frames: Vec<Frame> = Vec::with_capacity(self.frames.len() - lead);
        let (mut at, mut before) = (0.0, self.frames[lead].at);
        for (index, frame) in self.frames.iter().enumerate().skip(lead) {
            for message in &frame.messages {
                closing.apply(message);
            }
            at += (frame.at - before).clamp(0.0, LONGEST_FRAME);
            before = frame.at;
            frames.push(if index < end {
                Frame {
                    at,
                    ..frame.clone()
                }
            } else {
                // after the window, only what the map changed matters, to go back over it
                Frame {
                    at,
                    tick: frame.tick,
                    map: frame.map.clone(),
                    ..Frame::default()
                }
            });
        }
        Some(Reel {
            own,
            from,
            to,
            opening,
            frames,
            start: start - lead,
            end: end - lead,
            closing,
        })
    }
}

/// The mobs of a chunk that came, as a batch of their states; none when it has none.
pub fn mobs_of(update: &WorldUpdate) -> Option<ServerToClientMessage> {
    (!update.mobs.is_empty()).then(|| {
        ServerToClientMessage::MobStates(MobStates {
            tick: update.tick,
            mobs: (update.mobs.iter())
                .map(|(&id, mob)| MobUpdateEvent {
                    id,
                    mob: mob.clone(),
                })
                .collect(),
        })
    })
}

/// The changes of `journal`, each with what its cell holds after it: the before of the next
/// change of the cell, or what is there `now` for the last.
pub fn changes<T: Copy>(
    journal: Vec<(IVec3, Option<T>)>,
    now: impl Fn(IVec3) -> Option<T>,
) -> Vec<Change<T>> {
    let mut next: HashMap<IVec3, Option<T>> = HashMap::new();
    let mut changes: Vec<Change<T>> = journal
        .into_iter()
        .rev()
        .map(|(at, before)| {
            let after = next.get(&at).copied().unwrap_or_else(|| now(at));
            next.insert(at, before);
            Change { at, before, after }
        })
        .collect();
    changes.reverse();
    changes
}

/// A replay ready to play: the player of this client, the server's ticks of its window, the
/// state of the world its first frame starts from, its frames (`at` counted from the first), and
/// the state of the world at the end of the tape, which the game goes back to.
///
/// The frames before `start` lead to the window: they bring the states its first picture is
/// drawn between. Those from `end` came after it: they only tell what the map changed since.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Reel {
    pub own: PlayerId,
    pub from: u64,
    pub to: u64,
    pub opening: Replica,
    pub frames: Vec<Frame>,
    pub start: usize,
    pub end: usize,
    pub closing: Replica,
}

/// The picture of a moment of a reel: the tick the others were drawn at, the one the movers
/// were, the time of the day, and the player of the client that kept it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Picture {
    pub drawn: Option<f64>,
    /// The tick the others were drawn at by the last frame at or before the moment.
    pub frame: Option<f64>,
    pub movers: Option<f64>,
    pub time: u64,
    pub own: Option<OwnSeen>,
}

impl Reel {
    /// When the window starts and ends, in seconds of the reel.
    pub fn window(&self) -> (f64, f64) {
        (self.frames[self.start].at, self.frames[self.end - 1].at)
    }

    /// The picture at `at` seconds of the reel: that of the frame drawn then, or between the two
    /// around. Past the window, its last picture stays.
    pub fn picture(&self, at: f64) -> Picture {
        let frames = &self.frames[..self.end];
        // a frame is at its time whatever the rounding of the sums of the times
        let after = frames.partition_point(|frame| frame.at <= at + 1e-6);
        let from = &frames[after.saturating_sub(1)];
        let picture = Picture {
            drawn: from.drawn,
            frame: from.drawn,
            movers: from.movers,
            time: from.time,
            own: from.own,
        };
        let Some(to) = frames.get(after) else {
            return picture;
        };
        let t = ((at - from.at) / (to.at - from.at).max(1e-9)).clamp(0.0, 1.0);
        let mix = |a: Option<f64>, b: Option<f64>| match (a, b) {
            (Some(a), Some(b)) => Some(a + (b - a) * t),
            (a, _) => a,
        };
        Picture {
            drawn: mix(from.drawn, to.drawn),
            movers: mix(from.movers, to.movers),
            own: match (from.own, to.own) {
                (Some(a), Some(b)) => Some(a.mix(&b, t as f32)),
                (a, _) => a,
            },
            ..picture
        }
    }

    /// How each player stood at `at` seconds of the reel, that of this client as its double: as in
    /// the frame drawn then, or between the two around.
    pub fn stood(&self, at: f64) -> HashMap<PlayerId, Stood> {
        let frames = &self.frames[..self.end];
        let after = frames.partition_point(|frame| frame.at <= at + 1e-6);
        let from = &frames[after.saturating_sub(1)];
        let to = frames.get(after).unwrap_or(from);
        let t = ((at - from.at) / (to.at - from.at).max(1e-9)).clamp(0.0, 1.0);
        let stood = |&(player, stood): &(PlayerId, Stood)| {
            let next = to.stood.iter().find(|(id, _)| *id == player);
            let stood = next.map_or(stood, |(_, next)| stood.mix(next, t as f32));
            let id = if player == self.own { DOUBLE } else { player };
            (id, stood)
        };
        from.stood.iter().map(stood).collect()
    }

    /// The messages that take away what no list sent whole replaces: the vehicles and the
    /// disasters any moment of the reel may have shown.
    pub fn forget(&self) -> Vec<ServerToClientMessage> {
        let mut vehicles: Vec<VehicleId> = Vec::new();
        let mut disasters: Vec<DisasterId> = Vec::new();
        for replica in [&self.opening, &self.closing] {
            vehicles.extend(replica.vehicles.keys());
            disasters.extend(replica.disasters.keys());
        }
        for message in self.frames.iter().flat_map(|frame| &frame.messages) {
            match message {
                ServerToClientMessage::Vehicles(VehicleNews::Spawned(view)) => {
                    vehicles.push(view.id);
                }
                ServerToClientMessage::Feature(message) => {
                    if let Ok(DisasterMsg::Begin(spec)) = DisasterMsg::decode(message) {
                        disasters.push(spec.id);
                    }
                }
                _ => {}
            }
        }
        vehicles.sort_unstable();
        vehicles.dedup();
        disasters.sort_unstable();
        disasters.dedup();
        let ends = disasters.into_iter().filter_map(|id| {
            let end = DisasterMsg::End { id, settled: true };
            end.encode().ok().map(ServerToClientMessage::Feature)
        });
        vehicles
            .into_iter()
            .map(|id| ServerToClientMessage::Vehicles(VehicleNews::Removed(id)))
            .chain(ends)
            .collect()
    }
}

impl OwnSeen {
    /// Between this frame and the next one `to`, `t` of the way: where it was drawn, the pose of
    /// this one. A teleport is not slid across.
    fn mix(&self, to: &Self, t: f32) -> Self {
        let jumped = self.motion.teleport_epoch != to.motion.teleport_epoch
            || self.position.distance(to.position) > crate::player::interpolation::SNAP_DISTANCE;
        if jumped {
            return *self;
        }
        Self {
            motion: self.motion,
            position: self.position.lerp(to.position, t),
            look: self.look.slerp(to.look, t),
            eye: Transform {
                translation: self.eye.translation.lerp(to.eye.translation, t),
                rotation: self.eye.rotation.slerp(to.eye.rotation, t),
                scale: self.eye.scale,
            },
            fov: self.fov + (to.fov - self.fov) * t,
            hurt: match (self.hurt, to.hurt) {
                (Some(a), Some(b)) if a < b => Some(a + (b - a) * t),
                (hurt, _) => hurt,
            },
            frost: std::array::from_fn(|i| self.frost[i] + (to.frost[i] - self.frost[i]) * t),
            burns: self.burns,
            hands: match (self.hands, to.hands) {
                (Some(hands), Some(to)) => Some(std::array::from_fn(|hand| {
                    Some(hands[hand]?.mix(to[hand].as_ref(), t))
                })),
                (hands, _) => hands,
            },
        }
    }
}

/// `message` as a replay applies it: the player of this client as its double, the state of the
/// local player, which keeps its own, left out.
pub fn retarget(message: &ServerToClientMessage, own: PlayerId) -> ServerToClientMessage {
    use ServerToClientMessage as M;
    let id = |player: PlayerId| if player == own { DOUBLE } else { player };
    let mut message = message.clone();
    match &mut message {
        M::PlayerSnapshot(snapshot) => {
            snapshot.own = None;
            for motion in &mut snapshot.others {
                motion.id = id(motion.id);
            }
        }
        M::PlayerSpawn(spawn) => spawn.id = id(spawn.id),
        M::PlayerState(view) => view.id = id(view.id),
        M::PlayerLeft(player) => *player = id(*player),
        M::PlayerStruck(struck) => {
            struck.striker = id(struck.striker);
            struck.target = id(struck.target);
        }
        M::PlayerSlain(slain) => slain.id = id(slain.id),
        M::PortalShot { shooter, .. } => *shooter = id(*shooter),
        M::PortalFarShot { shooter, .. } => *shooter = id(*shooter),
        M::SpellCast(seen) => seen.caster = id(seen.caster),
        // the local player keeps its own beside its double's
        M::PlayerTeams(teams) => add_the_double(teams, own),
        M::PlayerLooks(looks) => add_the_double(looks, own),
        M::MobUpdate(update) => hunt_the_double(&mut update.mob, own),
        M::MobStates(states) => {
            for update in &mut states.mobs {
                hunt_the_double(&mut update.mob, own);
            }
        }
        M::DroppedItems(update) => {
            for (_, removal) in &mut update.removals {
                if let ItemRemoval::PickedUp(player) = removal {
                    *player = id(*player);
                }
            }
        }
        M::Scenery(changes) => {
            for change in changes {
                if let SceneryChange::Frozen { player, .. } = change {
                    *player = id(*player);
                }
            }
        }
        _ => {}
    }
    message
}

fn hunt_the_double(mob: &mut shared::world::ServerMob, own: PlayerId) {
    if let MobTarget::Player(player) = &mut mob.target {
        if *player == own {
            *player = DOUBLE;
        }
    }
}

fn add_the_double<T: Clone>(of_players: &mut Vec<(PlayerId, T)>, own: PlayerId) {
    let of_own = of_players.iter().find(|(id, _)| *id == own);
    if let Some((_, told)) = of_own.cloned() {
        of_players.push((DOUBLE, told));
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use shared::messages::mob::{MobMotions, PackedRotation};
    use shared::world::BlockId;

    fn motion(id: PlayerId, x: f32) -> PlayerMotion {
        PlayerMotion {
            id,
            position: Vec3::new(x, 0.0, 0.0),
            orientation: PackedRotation::of(Quat::IDENTITY),
            teleport_epoch: 0,
            pose: Default::default(),
        }
    }

    fn snapshot(tick: u64, others: Vec<PlayerMotion>) -> ServerToClientMessage {
        ServerToClientMessage::PlayerSnapshot(PlayerSnapshot {
            tick,
            own: None,
            others,
        })
    }

    fn spawn(id: PlayerId) -> ServerToClientMessage {
        ServerToClientMessage::PlayerSpawn(PlayerSpawnEvent {
            id,
            name: format!("p{id}"),
            data: Default::default(),
            skin: Default::default(),
        })
    }

    fn block(id: BlockId) -> Option<BlockData> {
        Some(BlockData::new(id, shared::world::BlockDirection::Front))
    }

    /// The player of this client at `x`, as its screen drew it.
    pub(crate) fn own_at(x: f32) -> OwnSeen {
        OwnSeen {
            motion: motion(1, x),
            position: Vec3::new(x, 0.0, 0.0),
            look: Quat::IDENTITY,
            eye: Transform::from_xyz(x, 0.8, 0.0),
            fov: 1.0,
            hurt: None,
            frost: [0.0; 2],
            burns: false,
            hands: Some([None; 2]),
        }
    }

    fn tape() -> Tape {
        Tape {
            own: Some(1),
            ..Default::default()
        }
    }

    /// Ends a frame of `tape` at `at` seconds, the others drawn at the tick `drawn`.
    fn frame(tape: &mut Tape, at: f64, drawn: f64, own: Option<OwnSeen>) {
        tape.end_frame(Frame {
            at,
            drawn: Some(drawn),
            own,
            ..Default::default()
        });
    }

    #[test]
    fn each_change_of_a_frame_knows_the_block_it_left_even_changed_twice() {
        let at = IVec3::new(1, 2, 3);
        let stone = BlockId::default();
        let changes = changes(vec![(at, None), (at, block(stone))], |_| None);
        assert_eq!(changes[0].before, None);
        assert_eq!(changes[0].after, changes[1].before);
        assert_eq!(changes[1].after, None, "the block there now");
    }

    #[test]
    fn a_reel_opens_on_what_the_frames_before_it_and_the_frames_dropped_told() {
        let mut tape = tape();
        // a player announced long before, moved since
        tape.record(&spawn(2));
        tape.record(&snapshot(60, vec![motion(2, 1.0)]));
        frame(&mut tape, 1.0, 58.0, None);
        let late = 1.0 + KEEP_SECONDS + 5.0;
        tape.record(&snapshot(6000, vec![motion(2, 5.0)]));
        frame(&mut tape, late, 5998.0, None);
        tape.record(&snapshot(6030, vec![motion(2, 6.0)]));
        frame(&mut tape, late + LEAD_SECONDS + 0.5, 6028.0, None);
        assert_eq!(tape.frames().len(), 2, "the oldest frame left the tape");
        let reel = tape.reel(6030, 6030).unwrap();
        let seen = &reel.opening.players[&2];
        assert!(seen.spawn.is_some(), "the announcement of a dropped frame");
        assert_eq!(seen.motion.unwrap().1.position.x, 5.0);
        assert_eq!(reel.closing.players[&2].motion.unwrap().1.position.x, 6.0);
        // the opening announces it where it was
        let opening = reel.opening.opening();
        let announced = opening.iter().find_map(|message| match message {
            ServerToClientMessage::PlayerSpawn(spawn) => Some(spawn.data.position.x),
            _ => None,
        });
        assert_eq!(announced, Some(5.0));
    }

    /// The mobs told of a tick, its players not yet: their states of that tick, which come after,
    /// are not late ones.
    #[test]
    fn an_opening_tells_each_state_with_its_own_tick() {
        let mut replica = Replica::default();
        replica.apply(&spawn(2));
        replica.apply(&snapshot(60, vec![motion(2, 1.0)]));
        let mob = shared::world::ServerMob::new(shared::world::MobKind::Cow, Vec3::ZERO);
        replica.apply(&ServerToClientMessage::MobStates(MobStates {
            tick: 62,
            mobs: vec![MobUpdateEvent { id: 4, mob }],
        }));
        let ticks: Vec<u64> = replica.opening().iter().filter_map(tick_of).collect();
        assert_eq!(ticks, [60, 62]);
    }

    /// The clock of a page may stand still from one frame to the next.
    #[test]
    fn two_frames_of_one_moment_are_the_second_picture_with_the_news_of_the_first() {
        let mut tape = tape();
        tape.record(&snapshot(60, vec![motion(2, 1.0)]));
        frame(&mut tape, 1.0, 57.9, None);
        tape.record(&snapshot(61, Vec::new()));
        frame(&mut tape, 1.0, 58.1, None);
        let [seen] = &tape.frames().iter().collect::<Vec<_>>()[..] else {
            panic!("one frame");
        };
        assert_eq!((seen.drawn, seen.messages.len()), (Some(58.1), 1));
    }

    /// The server tells who is there in its answer to the join alone: a player that came before
    /// this client was in none of its replays.
    #[test]
    fn a_player_there_before_this_client_is_in_its_replays() {
        let mut tape = Tape::default();
        let there = PlayerSpawnEvent {
            id: 2,
            name: "there".to_string(),
            data: Default::default(),
            skin: Default::default(),
        };
        tape.start_from(1, &[there], Default::default());
        for tick in 100..400u64 {
            tape.record(&snapshot(tick, vec![motion(2, 0.0)]));
            frame(&mut tape, tick as f64 / 60.0, tick as f64 - 2.0, None);
        }
        let reel = tape.reel(390, 399).unwrap();
        for moment in [&reel.opening, &reel.closing] {
            assert!(moment.players[&2].spawn.is_some() && moment.players[&2].motion.is_some());
        }
    }

    /// The inventory and the health a round gives back as its window ends come by messages of no
    /// tick, which a late or lost state leaves in a frame of the window's last tick.
    #[test]
    fn a_window_ends_before_the_frame_its_replay_was_asked_in() {
        let asked = |to: u64| {
            ServerToClientMessage::Replay(Some(shared::messages::ReplayView {
                from: 100,
                to,
                speed: 0.5,
                focus: Vec::new(),
                passes: 3,
                votes: 0,
                voters: 1,
                voted: false,
                caption: Default::default(),
            }))
        };
        // the window is over as it is asked for: the states of the ticks 104 and 105 are lost
        let play = |to: u64| {
            let mut tape = tape();
            for tick in 100..200u64 {
                if tick == 104 {
                    tape.record(&asked(to));
                } else if tick != 105 {
                    tape.record(&snapshot(tick, vec![motion(2, 0.0)]));
                }
                frame(&mut tape, tick as f64 / 60.0, tick as f64 - 2.0, None);
            }
            let reel = tape.reel(100, to).unwrap();
            reel.window().1 - reel.window().0
        };
        let ticks = |seconds: f64| (seconds * 60.0).round() as u64;
        assert_eq!(ticks(play(103)), 3, "until the frame before the request");
        // a window that goes on after it is asked for is played whole
        assert_eq!(ticks(play(163)), 63);
    }

    #[test]
    fn a_window_the_tape_holds_in_part_plays_from_the_first_frame_kept() {
        let mut tape = tape();
        for tick in 100..110u64 {
            tape.record(&snapshot(tick, vec![motion(2, 0.0)]));
            frame(&mut tape, tick as f64 / 60.0, tick as f64 - 2.0, None);
        }
        let reel = tape.reel(50, 105).expect("what the tape holds of it");
        assert_eq!(reel.frames[reel.start].tick, 100);
        assert_eq!(reel.frames[reel.end - 1].tick, 105);
        assert!(tape.reel(50, 60).is_none(), "nothing of it");
    }

    #[test]
    fn the_frames_of_a_reel_are_drawn_at_the_tick_and_with_the_player_they_were() {
        let mut tape = tape();
        // the clock of the others does not go as the frames do: it follows the network
        let drawn = [10.0, 10.7, 12.4, 13.0];
        for (index, drawn) in drawn.into_iter().enumerate() {
            let tick = 12 + index as u64;
            tape.record(&snapshot(tick, vec![motion(2, 0.0)]));
            let own = own_at(index as f32);
            frame(&mut tape, 5.0 + index as f64 * 0.016, drawn, Some(own));
        }
        let reel = tape.reel(12, 15).unwrap();
        let (start, end) = reel.window();
        for (index, drawn) in drawn.into_iter().enumerate() {
            let picture = reel.picture(start + index as f64 * 0.016);
            assert_eq!(picture.drawn, Some(drawn));
            assert_eq!(picture.own, Some(own_at(index as f32)));
        }
        // slowed down, between two frames: between what they drew
        let half = reel.picture(start + 0.008);
        assert!((half.drawn.unwrap() - 10.35).abs() < 1e-6);
        assert!((half.own.unwrap().eye.translation.x - 0.5).abs() < 1e-3);
        // past the window, the last picture stays, the others where the player last saw them
        assert_eq!(reel.picture(end + 1.0), reel.picture(end));
    }

    #[test]
    fn a_teleport_of_the_player_of_this_client_is_not_slid_across() {
        let before = own_at(0.0);
        let mut after = own_at(3.0);
        after.motion.teleport_epoch += 1;
        assert_eq!(before.mix(&after, 0.5), before);
    }

    #[test]
    fn a_mob_moves_in_the_replica_only_by_a_newer_motion() {
        let mut replica = Replica::default();
        let mob = shared::world::ServerMob::new(shared::world::MobKind::Cow, Vec3::ZERO);
        replica.apply(&ServerToClientMessage::MobStates(MobStates {
            tick: 10,
            mobs: vec![MobUpdateEvent { id: 4, mob }],
        }));
        let at = |x: f32| Vec3::new(x, 0.0, 0.0);
        replica.apply(&ServerToClientMessage::MobMotions(MobMotions::new(
            12,
            &[(4, at(2.0), Quat::IDENTITY)],
        )));
        replica.apply(&ServerToClientMessage::MobMotions(MobMotions::new(
            11,
            &[(4, at(1.0), Quat::IDENTITY)],
        )));
        assert_eq!(replica.mobs[&4].1.position, at(2.0));
        replica.apply(&ServerToClientMessage::MobSlain(4));
        assert!(replica.mobs.is_empty());
    }

    #[test]
    fn the_player_of_this_client_plays_as_its_double() {
        let message = snapshot(30, vec![motion(1, 0.0), motion(2, 0.0)]);
        let ServerToClientMessage::PlayerSnapshot(told) = retarget(&message, 1) else {
            panic!("a snapshot");
        };
        assert_eq!(told.others[0].id, DOUBLE);
        assert_eq!(told.others[1].id, 2);
        // its team is its double's too
        let teams = ServerToClientMessage::PlayerTeams(vec![(1, "red".into()), (2, "blue".into())]);
        let ServerToClientMessage::PlayerTeams(teams) = retarget(&teams, 1) else {
            panic!("the teams");
        };
        assert!(teams.contains(&(DOUBLE, "red".into())) && teams.contains(&(1, "red".into())));
    }

    #[test]
    fn a_roll_a_guard_and_a_bow_drawn_play_again_as_they_were_drawn() {
        let mut posed = motion(2, 0.0);
        posed.pose.footwork.roll_ms = 300;
        posed.pose.fencing.guard_ms = 120;
        posed.pose.bow_draw_ms = 400;
        let mut own = own_at(0.0);
        own.motion.pose.footwork.roll_ms = 200;
        let mut tape = tape();
        tape.record(&snapshot(10, vec![posed]));
        frame(&mut tape, 0.0, 8.0, Some(own));
        let reel = tape.reel(10, 10).expect("the window is on the tape");
        let others = reel.frames[0].messages.iter().find_map(|m| match m {
            ServerToClientMessage::PlayerSnapshot(snapshot) => Some(snapshot.others.clone()),
            _ => None,
        });
        assert_eq!(others, Some(vec![posed]));
        assert_eq!(
            reel.picture(0.0).own.map(|own| own.motion.pose),
            Some(own.motion.pose)
        );
    }

    #[test]
    fn what_this_client_holds_is_kept_as_its_screen_shows_it_not_as_the_server_tells() {
        let view = |health| PlayerStateView {
            id: 1,
            health,
            game_mode: Default::default(),
            death_cause: None,
            held: None,
            worn: Default::default(),
            passives: Default::default(),
            wings: None,
            cape: false,
            off_hand: None,
        };
        let mut tape = tape();
        tape.record(&ServerToClientMessage::PlayerState(view(3)));
        tape.record_view(view(7));
        tape.record_view(view(7));
        frame(&mut tape, 0.0, 0.0, None);
        let kept: Vec<u32> = (tape.frames()[0].messages.iter())
            .map(|message| match message {
                ServerToClientMessage::PlayerState(view) => view.health,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(kept, [7]);
    }

    #[test]
    fn the_screen_of_this_player_and_the_blocks_are_not_replayed_as_messages() {
        let mut tape = tape();
        tape.record(&ServerToClientMessage::OwnVitals(Default::default()));
        tape.record(&ServerToClientMessage::BlockUpdates(Default::default()));
        frame(&mut tape, 0.0, 0.0, None);
        assert!(tape.frames()[0].messages.is_empty());
    }
}
