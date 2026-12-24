//! World plans: a small JSON description of a world that an AI or a script can write and edit
//! (`docs/reference/world-mcp.md`). The game turns a plan into chunks, block access marks,
//! dummies and Rasa rules when it loads it into the world builder or starts a world from it.
//!
//! A plan holds boxes and single blocks to place, dummies, the cells marked for breaking and for
//! placing in practice mode, and rules of the rulebook. Block names are the content names
//! (`oak_planks`, `stone`, `air` clears a cell). The plan is compiled in order: boxes, then
//! blocks, then dummies; a dummy also places its `dummy` block.

use std::collections::{BTreeMap, HashMap};

use bevy::math::IVec3;
use serde::{Deserialize, Serialize};

use crate::players::skin::PlayerSkin;
use crate::world::access::MAX_ACCESS_CELLS;
use crate::world::{
    global_block_to_chunk_pos, sanitize_rules, BlockAccess, BlockData, BlockDirection, BlockId,
    Chunk, DummyAnimation, DummyData, Rule,
};
use crate::CHUNK_SIZE;

/// The largest box a plan may fill, in blocks on each side.
pub const MAX_PLAN_BOX_SIDE: i32 = 128;
/// The most blocks one box may touch.
pub const MAX_PLAN_BOX_VOLUME: i64 = 262_144;
/// The coordinates a plan may reach: between `-MAX_PLAN_COORD` and `MAX_PLAN_COORD`, and from
/// the floor to the build ceiling.
pub const MAX_PLAN_COORD: i32 = 1024;
/// The highest cell a plan may place a block in.
pub const MAX_PLAN_HEIGHT: i32 = 512;

/// A box of blocks of a plan, both corners inclusive. The block `"air"` clears the cells.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PlanBox {
    pub from: [i32; 3],
    pub to: [i32; 3],
    pub block: String,
}

/// One block of a plan. The block `"air"` clears the cell.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PlanBlock {
    pub at: [i32; 3],
    pub block: String,
}

/// A dummy of a plan: its cell, its skin, its animation and its texts by language. The compiler
/// places its `dummy` block.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PlanDummy {
    pub at: [i32; 3],
    #[serde(default = "default_skin")]
    pub skin: String,
    #[serde(default = "default_animation")]
    pub animation: String,
    #[serde(default)]
    pub texts: BTreeMap<String, String>,
}

fn default_skin() -> String {
    PlayerSkin::default_skin_name().to_string()
}

fn default_animation() -> String {
    DummyAnimation::Idle.key().to_string()
}

/// A world written as JSON for the game and for tools (`crates/world-mcp`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct WorldPlan {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub boxes: Vec<PlanBox>,
    #[serde(default)]
    pub blocks: Vec<PlanBlock>,
    #[serde(default)]
    pub dummies: Vec<PlanDummy>,
    /// The cells a practice player may break, as `[x, y, z]`.
    #[serde(default)]
    pub breakable: Vec<[i32; 3]>,
    /// The cells a practice player may put a block on, as `[x, y, z]`.
    #[serde(default)]
    pub placeable: Vec<[i32; 3]>,
    /// The rules of the rulebook, in Rasa.
    #[serde(default)]
    pub rules: Vec<Rule>,
}

impl Default for WorldPlan {
    fn default() -> Self {
        Self {
            name: "World".to_string(),
            boxes: Vec::new(),
            blocks: Vec::new(),
            dummies: Vec::new(),
            breakable: Vec::new(),
            placeable: Vec::new(),
            rules: Vec::new(),
        }
    }
}

impl WorldPlan {
    /// Reads a plan from JSON.
    pub fn from_json(text: &str) -> Result<Self, String> {
        serde_json::from_str(text).map_err(|err| format!("not a world plan: {err}"))
    }

    /// Writes the plan as pretty JSON.
    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|err| err.to_string())
    }
}

/// What a compiled plan holds: the chunks, the marks, the dummies and the rules.
#[derive(Clone, Debug, Default)]
pub struct PlannedWorld {
    pub name: String,
    pub map: HashMap<IVec3, Chunk>,
    pub access: BlockAccess,
    pub dummies: HashMap<IVec3, DummyData>,
    pub rules: Vec<Rule>,
}

fn cell_of(at: [i32; 3], what: &str) -> Result<IVec3, String> {
    if at[0].abs() > MAX_PLAN_COORD || at[2].abs() > MAX_PLAN_COORD {
        return Err(format!(
            "{what} [{}, {}, {}] is outside the plan bounds",
            at[0], at[1], at[2]
        ));
    }
    if !(0..=MAX_PLAN_HEIGHT).contains(&at[1]) {
        return Err(format!(
            "{what} [{}, {}, {}] is outside the height 0..={MAX_PLAN_HEIGHT}",
            at[0], at[1], at[2]
        ));
    }
    Ok(IVec3::new(at[0], at[1], at[2]))
}

/// Compiles a plan into chunks, access marks, dummies and rules. Every block name is checked
/// against the content of the process; the first error names what is wrong and where.
pub fn compile_plan(plan: &WorldPlan) -> Result<PlannedWorld, String> {
    let mut map: HashMap<IVec3, Chunk> = HashMap::new();
    for (index, entry) in plan.boxes.iter().enumerate() {
        let from = cell_of(entry.from, &format!("boxes[{index}].from"))?;
        let to = cell_of(entry.to, &format!("boxes[{index}].to"))?;
        let min = from.min(to);
        let max = from.max(to);
        let side = |a: i32, b: i32| i64::from(a - b) + 1;
        let volume = side(min.x, max.x) * side(min.y, max.y) * side(min.z, max.z);
        if side(min.x, max.x) > MAX_PLAN_BOX_SIDE as i64
            || side(min.y, max.y) > MAX_PLAN_BOX_SIDE as i64
            || side(min.z, max.z) > MAX_PLAN_BOX_SIDE as i64
            || volume > MAX_PLAN_BOX_VOLUME
        {
            return Err(format!(
                "boxes[{index}] is too large: at most {MAX_PLAN_BOX_SIDE} blocks on a side and {MAX_PLAN_BOX_VOLUME} cells"
            ));
        }
        let block = block_or_air(&entry.block, &format!("boxes[{index}]"))?;
        for x in min.x..=max.x {
            for y in min.y..=max.y {
                for z in min.z..=max.z {
                    put(&mut map, IVec3::new(x, y, z), block);
                }
            }
        }
    }
    for (index, entry) in plan.blocks.iter().enumerate() {
        let at = cell_of(entry.at, &format!("blocks[{index}].at"))?;
        let block = block_or_air(&entry.block, &format!("blocks[{index}]"))?;
        put(&mut map, at, block);
    }
    let mut dummies = HashMap::new();
    for (index, entry) in plan.dummies.iter().enumerate() {
        let at = cell_of(entry.at, &format!("dummies[{index}].at"))?;
        let animation = DummyAnimation::ALL
            .into_iter()
            .find(|known| known.key().eq_ignore_ascii_case(entry.animation.trim()))
            .ok_or_else(|| {
                format!(
                    "dummies[{index}].animation {:?} is not one of idle, wave, bow, cheer, dance, point",
                    entry.animation
                )
            })?;
        let skin = PlayerSkin::BuiltIn(entry.skin.trim().to_string());
        if !matches!(&skin, PlayerSkin::BuiltIn(name) if crate::players::skin::BUILT_IN_SKINS.contains(&name.as_str()))
        {
            return Err(format!(
                "dummies[{index}].skin {:?} is not a skin of the game",
                entry.skin
            ));
        }
        let data = DummyData {
            skin,
            animation,
            texts: entry.texts.clone(),
            locked: true,
        }
        .sanitized();
        put(&mut map, at, Some(BlockId::Dummy));
        dummies.insert(at, data);
    }
    let access = BlockAccess {
        breakable: plan
            .breakable
            .iter()
            .map(|&at| cell_of(at, "breakable"))
            .collect::<Result<Vec<_>, _>>()?,
        placeable: plan
            .placeable
            .iter()
            .map(|&at| cell_of(at, "placeable"))
            .collect::<Result<Vec<_>, _>>()?,
        placed: Vec::new(),
    };
    if access.breakable.len() > MAX_ACCESS_CELLS || access.placeable.len() > MAX_ACCESS_CELLS {
        return Err(format!(
            "a plan marks at most {MAX_ACCESS_CELLS} cells for breaking and {MAX_ACCESS_CELLS} for placing"
        ));
    }
    let access = access.sanitized();
    Ok(PlannedWorld {
        name: plan.name.clone(),
        map,
        access,
        dummies,
        rules: sanitize_rules(plan.rules.clone()),
    })
}

/// The block of a plan entry: `Some(id)` for a block, `None` for `"air"`.
fn block_or_air(name: &str, where_at: &str) -> Result<Option<BlockId>, String> {
    let name = name.trim().to_ascii_lowercase();
    if name == "air" || name == "empty" {
        return Ok(None);
    }
    BlockId::from_name(&name)
        .map(Some)
        .ok_or_else(|| format!("{where_at}: unknown block {name:?}"))
}

/// Places `block` at `at`, or clears the cell when it is `None`.
fn put(map: &mut HashMap<IVec3, Chunk>, at: IVec3, block: Option<BlockId>) {
    let chunk_pos = global_block_to_chunk_pos(&at);
    match block {
        Some(id) => {
            let chunk = map.entry(chunk_pos).or_insert_with(Chunk::new);
            let local = at - chunk_pos * CHUNK_SIZE;
            chunk.set(local, BlockData::new(id, BlockDirection::Front));
        }
        None => {
            if let Some(chunk) = map.get_mut(&chunk_pos) {
                let local = at - chunk_pos * CHUNK_SIZE;
                chunk.remove(local);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan() -> WorldPlan {
        WorldPlan::from_json(
            r#"{
                "name": "Test",
                "boxes": [{"from": [-1, 64, -1], "to": [1, 64, 1], "block": "grass"}],
                "blocks": [{"at": [0, 65, 0], "block": "oak_planks"}],
                "dummies": [{"at": [2, 65, 2], "skin": "Miner", "animation": "wave", "texts": {"en": "Hello"}}],
                "breakable": [[0, 65, 0], [0, 65, 0]],
                "placeable": [[1, 64, 0]],
                "rules": [{"id": "r1", "name": "Rule", "source": "if time.tick() < 10: panel.small(\"hi\", 2)"}]
            }"#,
        )
        .unwrap()
    }

    #[test]
    fn a_plan_compiles_blocks_dummies_marks_and_rules() {
        let world = compile_plan(&plan()).unwrap();
        let at = |pos: IVec3| {
            let chunk_pos = global_block_to_chunk_pos(&pos);
            world
                .map
                .get(&chunk_pos)
                .and_then(|chunk| chunk.get(pos - chunk_pos * CHUNK_SIZE))
                .map(|block| block.id)
        };
        assert_eq!(at(IVec3::new(0, 64, 0)), Some(BlockId::Grass));
        assert_eq!(at(IVec3::new(0, 65, 0)), Some(BlockId::OakPlanks));
        assert_eq!(at(IVec3::new(2, 65, 2)), Some(BlockId::Dummy));
        assert!(world.access.allows_break(IVec3::new(0, 65, 0)));
        assert!(world.access.allows_place(IVec3::new(1, 64, 0)));
        assert_eq!(world.dummies[&IVec3::new(2, 65, 2)].text("en"), "Hello");
        assert_eq!(world.rules.len(), 1);
    }

    #[test]
    fn an_unknown_block_names_its_entry_and_nothing_is_placed() {
        let mut plan = plan();
        plan.blocks[0].block = "not_a_block".into();
        let error = compile_plan(&plan).unwrap_err();
        assert!(
            error.contains("blocks[0]") && error.contains("not_a_block"),
            "{error}"
        );
    }

    #[test]
    fn air_clears_a_cell_of_a_box() {
        let mut plan = plan();
        plan.blocks.push(PlanBlock {
            at: [0, 64, 0],
            block: "air".into(),
        });
        let world = compile_plan(&plan).unwrap();
        let chunk_pos = global_block_to_chunk_pos(&IVec3::new(0, 64, 0));
        let at = IVec3::new(0, 64, 0) - chunk_pos * CHUNK_SIZE;
        assert!(world.map[&chunk_pos].get(at).is_none());
    }
}
