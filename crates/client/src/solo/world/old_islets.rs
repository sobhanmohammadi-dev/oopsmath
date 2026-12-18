//! The worlds saved before format version 11 had sky islets: rounded cubes of grassy rock over
//! the clouds, one in about every other region of 320 blocks, placed by the seed. They are gone,
//! but a chunk once generated is saved: the first time such a world is opened, `clear` takes out
//! of its chunks the islets nobody built on. One that holds a block of any other kind than its
//! own is left whole, with what was built there.

use std::collections::HashSet;
use std::path::Path;

use bevy::log::{info, warn};
use bevy::math::{IVec2, IVec3};
use shared::world::crystals::Crystal;
use shared::world::{
    splitmix64, to_global_pos, to_local_pos, BlockData, BlockId, Chunk, TerrainNoises, SEA_LEVEL,
};
use shared::CHUNK_SIZE;

use super::chunk_files::{read_chunk, saved_areas, CHUNKS_DIR, REGION_SIZE};
use super::container_files::{insert_with_contents, read_chunk_contents};
use super::data::ServerWorldMap;

/// The first format version whose worlds have no islet.
pub const NO_ISLETS_VERSION: u32 = 11;

// How the islets were drawn: never to be tuned, they are those of the saved worlds
const REGION: i32 = 320;
const INSET: i32 = 48;
const CHANCE: i32 = 50;
const SMALLEST: i32 = 8;
const LARGEST: i32 = 18;
/// The top of the clouds, and the air over it.
const FLOOR: i32 = 196 + 4;
const DRAWN_SPAN: i32 = 40;
const HIGHEST_CENTRE: i32 = FLOOR + LARGEST + DRAWN_SPAN + 20;
const CLEARANCE: i32 = 32;
const GROUND_STEP: usize = 8;
const REACH_SCALE: f32 = 1.6;
const SPAWN_CLEAR: f32 = 192.0;
const SALT: u64 = 0x15_1e75;
/// How far over an islet its trees rose, and how far under it its vines hung.
const ABOVE: i32 = 8;
const BELOW: i32 = 4;

/// The box of cells, both corners included, of the islet `region` held in the world of `seed`,
/// its trees and its vines included.
fn islet(seed: u32, terrain: &TerrainNoises, region: IVec2) -> Option<(IVec3, IVec3)> {
    let mut state = splitmix64(
        splitmix64(u64::from(seed) ^ SALT)
            ^ (region.x as u32 as u64)
            ^ ((region.y as u32 as u64) << 32),
    );
    let mut draw = |count: i32| {
        state = splitmix64(state);
        (state >> 33) as i32 % count
    };
    if draw(100) >= CHANCE {
        return None;
    }
    let span = REGION - 2 * INSET;
    let column = region * REGION + INSET + IVec2::new(draw(span), draw(span));
    let half = SMALLEST + draw(LARGEST - SMALLEST + 1);
    let drawn = FLOOR + half + draw(DRAWN_SPAN + 1);
    let reach = (REACH_SCALE * half as f32).ceil() as i32;
    if column.as_vec2().length() - reach as f32 <= SPAWN_CLEAR
        || !terrain.may_build(column - reach, column + reach)
    {
        return None;
    }
    let mut ground = SEA_LEVEL;
    for dx in (-reach..=reach).step_by(GROUND_STEP) {
        for dz in (-reach..=reach).step_by(GROUND_STEP) {
            ground = ground.max(terrain.column_shape(column.x + dx, column.y + dz).height);
        }
    }
    let y = drawn.max(ground + CLEARANCE + reach);
    (y <= HIGHEST_CENTRE).then(|| {
        let centre = IVec3::new(column.x, y, column.y);
        (
            centre - half - IVec3::Y * BELOW,
            centre + half + IVec3::Y * ABOVE,
        )
    })
}

/// Whether `block` is of a kind the islets were made of.
fn natural(block: &BlockData) -> bool {
    let named = |name| BlockId::from_name(name) == Some(block.id);
    matches!(
        block.id,
        BlockId::Grass
            | BlockId::Dirt
            | BlockId::Stone
            | BlockId::OakLog
            | BlockId::OakLeaves
            | BlockId::TallGrass
            | BlockId::Dandelion
            | BlockId::Poppy
    ) || ["moss", "meteoric_iron_ore", "cave_vine"]
        .into_iter()
        .any(named)
        || Crystal::of_block(IVec3::ZERO, block).is_some()
}

/// The chunks of the box `low..=high` that `read` gives and that hold some block of it, without
/// those blocks; none when one of them is not `natural`: somebody built there.
fn cleared(
    (low, high): (IVec3, IVec3),
    read: &dyn Fn(IVec3) -> Option<Chunk>,
) -> Vec<(IVec3, Chunk)> {
    let chunk_of = |cell: IVec3| cell.div_euclid(IVec3::splat(CHUNK_SIZE));
    let (first, last) = (chunk_of(low), chunk_of(high));
    let mut chunks = Vec::new();
    for x in first.x..=last.x {
        for y in first.y..=last.y {
            for z in first.z..=last.z {
                let pos = IVec3::new(x, y, z);
                let Some(mut chunk) = read(pos) else {
                    continue;
                };
                let cells: Vec<(IVec3, bool)> = chunk
                    .iter()
                    .map(|(local, block)| (to_global_pos(&pos, &local), natural(block)))
                    .filter(|(cell, _)| cell.cmpge(low).all() && cell.cmple(high).all())
                    .collect();
                if cells.iter().any(|(_, natural)| !natural) {
                    return Vec::new();
                }
                if cells.is_empty() {
                    continue;
                }
                for (cell, _) in cells {
                    chunk.remove(to_local_pos(&cell));
                }
                chunks.push((pos, chunk));
            }
        }
    }
    chunks
}

/// Takes the islets nobody built on out of the world of the folder `world_dir`, saved before
/// `NO_ISLETS_VERSION`, of `seed` and whose ground `terrain` makes. The next save writes it.
/// Interrupted before, it is done again when the world is next opened.
pub fn clear(world_map: &mut ServerWorldMap, seed: u32, terrain: &TerrainNoises, world_dir: &Path) {
    let chunks_dir = world_dir.join(CHUNKS_DIR);
    let areas = match saved_areas(&chunks_dir) {
        Ok(areas) => areas,
        Err(err) => {
            warn!(
                "Could not look for the sky islets of {}: {err}",
                chunks_dir.display()
            );
            return;
        }
    };
    // an area is a region of chunks at most, which may meet two regions of the sky each way
    let side = REGION_SIZE * CHUNK_SIZE - 1;
    let regions: HashSet<IVec2> = areas
        .into_iter()
        .flat_map(|corner| {
            [(0, 0), (side, 0), (0, side), (side, side)]
                .map(|(x, z)| (corner + IVec2::new(x, z)).div_euclid(IVec2::splat(REGION)))
        })
        .collect();
    let numbers = world_map.numbers.clone();
    let read = |pos: IVec3| read_chunk(&chunks_dir, pos).map(|chunk| numbers.blocks.read(chunk));
    let mut gone = 0;
    for region in regions {
        let Some(islet) = islet(seed, terrain, region) else {
            continue;
        };
        let chunks = cleared(islet, &read);
        gone += usize::from(!chunks.is_empty());
        for (pos, chunk) in chunks {
            let contents = numbers.read_contents(read_chunk_contents(world_dir, pos));
            insert_with_contents(&mut world_map.chunks, pos, chunk, contents);
            world_map.dirty_chunks.insert(pos);
        }
    }
    info!("{gone} sky islets taken out of the world");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solo::world::chunk_files::write_chunk_in_region;
    use shared::world::BlockDirection;
    use std::collections::HashMap;

    fn block(id: BlockId) -> BlockData {
        BlockData::new(id, BlockDirection::Front)
    }

    /// The world of seed 42 with its first islet saved as a lump of stone, a block of `also` on
    /// it, and a block of stone beside its box, opened and cleared: whether the heart, `also` and
    /// the block beside it are still there.
    fn after_clearing(also: BlockId) -> [bool; 3] {
        let terrain = TerrainNoises::new(42);
        let (low, high) = (-4..4)
            .flat_map(|x| (-4..4).map(move |z| IVec2::new(x, z)))
            .find_map(|region| islet(42, &terrain, region))
            .expect("an islet near the origin");
        let heart = (low + high) / 2;
        let cells = [heart, heart + IVec3::Y, low - IVec3::X];
        let dir = tempfile::tempdir().unwrap();
        let chunk_of = |cell: IVec3| cell.div_euclid(IVec3::splat(CHUNK_SIZE));
        let mut saved: HashMap<IVec3, Chunk> = HashMap::new();
        for (cell, id) in cells
            .into_iter()
            .zip([BlockId::Stone, also, BlockId::Stone])
        {
            let chunk = saved.entry(chunk_of(cell)).or_default();
            chunk.set(to_local_pos(&cell), block(id));
        }
        let chunks_dir = dir.path().join(CHUNKS_DIR);
        std::fs::create_dir_all(&chunks_dir).unwrap();
        for (pos, chunk) in &saved {
            write_chunk_in_region(&chunks_dir, *pos, chunk).unwrap();
        }
        let mut map = ServerWorldMap::default();
        clear(&mut map, 42, &terrain, dir.path());
        cells.map(|cell| {
            let pos = chunk_of(cell);
            match map.chunks.chunk(pos) {
                Some(chunk) => {
                    assert!(map.dirty_chunks.contains(&pos), "written by the next save");
                    chunk.get(to_local_pos(&cell)).is_some()
                }
                // left as its file has it
                None => true,
            }
        })
    }

    #[test]
    fn an_islet_of_an_older_world_goes_and_what_is_beside_it_stays() {
        assert_eq!(after_clearing(BlockId::Grass), [false, false, true]);
    }

    #[test]
    fn an_islet_somebody_built_on_is_left_whole() {
        assert_eq!(after_clearing(BlockId::OakPlanks), [true, true, true]);
    }
}
