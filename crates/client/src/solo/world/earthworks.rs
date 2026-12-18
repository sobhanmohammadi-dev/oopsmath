//! The bed of the railway tracks (`docs/rfcs/trains.md`, lot 3): each section laid with its bed
//! asked for (`Tracks::unbuilt`) has the land cut, filled or bridged along it, as blocks of the
//! world, from one end to the other as its chunks are loaded. The bed is ballast; over a hollow of
//! a few blocks it stands on a bank, over a deeper one on a deck of hewn stone with its piers;
//! above it the way is cleared as wide and as high as a train, and lined where water would pour
//! in. What holds something, and what cannot be broken, is left where it is.

use std::collections::HashMap;

use bevy::math::{IVec3, Vec3};
use bevy::prelude::*;
use shared::world::track::{Curve, Section};
use shared::world::{
    global_block_to_chunk_pos, BlockData, BlockDirection, BlockHitbox, BlockId, ChunkMap,
};

use crate::solo::world::data::ServerWorldMap;

/// Half the width of the bed, of the way cleared over it, and of the lining around that.
const BED: f32 = 2.6;
const CLEAR: f32 = 3.6;
const LINED: f32 = 4.6;
/// How high the way is cleared over the bed, in blocks.
pub const HEADROOM: i32 = 8;
/// How deep a hollow a bank fills: over a deeper one, the track is on a deck.
const BANK: i32 = 4;
/// How far apart the piers of a deck are along the track, how long one is, and how deep it goes.
const PIER_STEP: f32 = 8.0;
const PIER: f32 = 1.5;
const PIER_DEPTH: i32 = 96;
/// The columns of blocks made in a tick: about six blocks of track.
const COLUMNS_PER_TICK: usize = 60;

/// A column of blocks by the track.
#[derive(Clone, Copy, Debug)]
struct Column {
    x: i32,
    z: i32,
    /// How high the track is there, how far along it, and how far aside.
    y: f32,
    along: f32,
    aside: f32,
}

/// The sections whose bed is being made: their columns, from their first end on, and how many
/// are done.
#[derive(Resource, Default)]
pub struct Earthworks(HashMap<Section, (Vec<Column>, usize)>);

/// Makes a little more of the bed of the first section unbuilt whose land is loaded.
pub fn earthworks_system(mut world_map: ResMut<ServerWorldMap>, mut works: ResMut<Earthworks>) {
    let chunks = &mut world_map.chunks;
    if chunks.tracks().unbuilt().next().is_none() {
        works.0.clear();
        return;
    }
    let unbuilt: Vec<Section> = chunks.tracks().unbuilt().copied().collect();
    works.0.retain(|section, _| unbuilt.contains(section));
    for section in unbuilt {
        let (columns, done) = works.0.entry(section).or_insert_with(|| {
            let globes = chunks.globes();
            let curve = chunks.tracks().curve(&section, globes);
            (curve.map_or_else(Vec::new, |curve| columns(&curve)), 0)
        });
        let next = &columns[*done..columns.len().min(*done + COLUMNS_PER_TICK)];
        if !next.iter().all(|column| is_loaded(chunks, column)) {
            continue;
        }
        for column in next {
            build(chunks, column);
        }
        *done += next.len();
        if *done == columns.len() {
            chunks.tracks_mut().set_built(section, true);
            works.0.remove(&section);
        }
        return;
    }
}

/// The columns by `curve`, each once, where the track is the nearest to it.
fn columns(curve: &Curve) -> Vec<Column> {
    const ALONG: f32 = 0.4;
    const ASIDE: f32 = 0.5;
    let steps = (curve.length() / ALONG).ceil().max(1.0);
    let sides = (LINED / ASIDE).ceil() as i32;
    let mut found: HashMap<(i32, i32), Column> = HashMap::new();
    for i in 0..=steps as u32 {
        let along = curve.length() * i as f32 / steps;
        let point = curve.point(along);
        let side = point.along.cross(Vec3::Y).normalize_or(Vec3::X);
        for j in -sides..=sides {
            let at = point.at + side * (j as f32 * ASIDE);
            let (x, z) = (at.x.floor() as i32, at.z.floor() as i32);
            let centre = Vec3::new(x as f32 + 0.5, point.at.y, z as f32 + 0.5);
            let column = Column {
                x,
                z,
                y: point.at.y,
                along,
                aside: centre.distance(point.at),
            };
            let known = found.entry((x, z)).or_insert(column);
            if column.aside < known.aside {
                *known = column;
            }
        }
    }
    let mut columns: Vec<Column> = found
        .into_values()
        .filter(|column| column.aside <= LINED)
        .collect();
    columns.sort_by(|a, b| (a.along.total_cmp(&b.along)).then_with(|| (a.x, a.z).cmp(&(b.x, b.z))));
    columns
}

/// The first cell over the bed, in the column.
fn top_of(column: &Column) -> i32 {
    (column.y + 0.02).floor() as i32
}

fn is_loaded(chunks: &ChunkMap, column: &Column) -> bool {
    let top = top_of(column);
    [top - BANK - 2, top + HEADROOM].iter().all(|&y| {
        let cell = IVec3::new(column.x, y, column.z);
        chunks.is_chunk_loaded(global_block_to_chunk_pos(&cell))
    })
}

/// Whether `block` holds the land up: neither a liquid nor a plant.
fn holds(block: Option<&BlockData>) -> bool {
    block.is_some_and(|block| {
        !is_liquid(block) && !block.id.is_replaceable() && block.get_hitbox() != BlockHitbox::None
    })
}

fn is_liquid(block: &BlockData) -> bool {
    shared::world::liquid::Liquid::of(block.id).is_some()
}

/// Whether the works leave the block at `cell` where it is: what holds something, what cannot be
/// broken.
fn is_kept(chunks: &ChunkMap, cell: IVec3) -> bool {
    chunks.get_block(cell).is_some_and(|block| {
        !is_liquid(block)
            && (block.id.is_container()
                || chunks.furnace(cell).is_some()
                || block.id.get_hardness().is_none())
    })
}

fn put(chunks: &mut ChunkMap, cell: IVec3, id: BlockId) {
    if !is_kept(chunks, cell) && chunks.get_block(cell).is_none_or(|block| block.id != id) {
        chunks.set_block(cell, BlockData::new(id, BlockDirection::Front));
    }
}

/// Makes the column: cleared over the bed, the bed under the track, and what holds it up.
fn build(chunks: &mut ChunkMap, column: &Column) {
    let top = top_of(column);
    let at = |y: i32| IVec3::new(column.x, y, column.z);
    if column.aside <= CLEAR {
        for y in top..top + HEADROOM {
            if chunks.get_block(at(y)).is_some() && !is_kept(chunks, at(y)) {
                chunks.remove_block(at(y));
            }
        }
    }
    // the wall and the roof that hold the water out
    let wall = if column.aside > CLEAR {
        top - 1
    } else {
        top + HEADROOM
    };
    for y in wall..=top + HEADROOM {
        if chunks.get_block(at(y)).is_some_and(is_liquid) {
            put(chunks, at(y), BlockId::HewnStone);
        }
    }
    if column.aside > BED {
        // the way stands dry beside the bed too
        if column.aside <= CLEAR && chunks.get_block(at(top - 1)).is_some_and(is_liquid) {
            put(chunks, at(top - 1), BlockId::HewnStone);
        }
        return;
    }
    put(chunks, at(top - 1), BlockId::Ballast);
    let ground = (1..=PIER_DEPTH).find(|deep| holds(chunks.get_block(at(top - 1 - deep))));
    match ground {
        Some(deep) if deep <= BANK + 1 => {
            for y in top - deep..top - 1 {
                let wet = chunks.get_block(at(y)).is_some_and(is_liquid);
                let fill = if wet {
                    BlockId::Cobblestone
                } else {
                    BlockId::Dirt
                };
                put(chunks, at(y), fill);
            }
        }
        _ => {
            put(chunks, at(top - 2), BlockId::HewnStone);
            let pier = column.along.rem_euclid(PIER_STEP) < PIER && column.aside > 1.0;
            let bottom = ground.filter(|_| pier).map_or(top - 2, |deep| top - deep);
            for y in bottom..top - 2 {
                put(chunks, at(y), BlockId::HewnStone);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::track::TrackPoint;
    use shared::world::track_plan;

    /// A world of stone under `height`, with a track over it at 8, and its bed made.
    fn railway(height: impl Fn(i32) -> i32, water: i32) -> ServerWorldMap {
        let mut world_map = ServerWorldMap {
            chunks: ChunkMap::with_loaded_region(IVec3::new(-16, -48, -80), IVec3::new(15, 47, 15)),
            ..Default::default()
        };
        let chunks = &mut world_map.chunks;
        for z in -80..=15 {
            for x in -16..16 {
                for y in height(z)..water {
                    chunks.set_block(
                        IVec3::new(x, y, z),
                        BlockData::new(BlockId::Water, BlockDirection::Front),
                    );
                }
            }
            chunks.fill_box(
                IVec3::new(-16, -48, z),
                IVec3::new(15, height(z) - 1, z),
                BlockId::Stone,
            );
        }
        let globes = chunks.globes().clone();
        let from = TrackPoint {
            at: Vec3::new(0.5, 8.0, 0.5),
            along: Vec3::NEG_Z,
        };
        let to = Vec3::new(0.5, 8.0, -60.0);
        let plan = track_plan::plan(chunks.tracks(), &globes, from, to).unwrap();
        for section in track_plan::lay(chunks.tracks_mut(), &globes, &plan).unwrap() {
            chunks.tracks_mut().set_built(section, false);
        }
        let mut app = App::new();
        app.insert_resource(world_map)
            .init_resource::<Earthworks>()
            .add_systems(Update, earthworks_system);
        let unbuilt = |app: &App| {
            let map = app.world().resource::<ServerWorldMap>();
            map.chunks.tracks().unbuilt().count()
        };
        for _ in 0..1000 {
            if unbuilt(&app) == 0 {
                break;
            }
            app.update();
        }
        assert_eq!(unbuilt(&app), 0);
        app.world_mut().remove_resource().unwrap()
    }

    /// Whether a train may go by at `z`: a bed under the track and nothing over it.
    fn is_clear(world_map: &ServerWorldMap, z: i32) -> bool {
        let block = |x, y| world_map.chunks.get_block(IVec3::new(x, y, z));
        (-2..=2).all(|x| {
            block(x, 7).is_some_and(|block| block.id == BlockId::Ballast)
                && (8..8 + HEADROOM).all(|y| block(x, y).is_none())
        })
    }

    /// The bug caught: a track drawn through a hill that no train could go through, or over a
    /// valley with nothing under it.
    #[test]
    fn a_track_is_dug_through_a_hill_and_held_over_a_hollow_and_a_valley() {
        let height = |z: i32| match z {
            -20..=-10 => 30,
            -30..=-24 => 6,
            -50..=-34 => -20,
            _ => 8,
        };
        let world_map = railway(height, -48);
        for z in -59..=0 {
            assert!(is_clear(&world_map, z), "{z}");
        }
        let block = |y, z| {
            world_map
                .chunks
                .get_block(IVec3::new(2, y, z))
                .map(|b| b.id)
        };
        // the hill is still there over the tunnel, and beside it
        assert_eq!(block(20, -15), Some(BlockId::Stone));
        assert_eq!(block(6, -27), Some(BlockId::Dirt));
        assert_eq!(block(6, -42), Some(BlockId::HewnStone));
        // a pier here and there, not a wall
        let piers = (-49..=-35).filter(|&z| block(-10, z).is_some()).count();
        assert!((1..8).contains(&piers), "{piers}");
    }

    /// The bug caught: a track under the water flooded as it is dug.
    #[test]
    fn a_track_under_the_water_is_kept_dry() {
        let world_map = railway(|_| 4, 30);
        for z in -59..=0 {
            assert!(is_clear(&world_map, z), "{z}");
            for (x, y) in [(5, 9), (-5, 9), (0, 8 + HEADROOM)] {
                let block = world_map.chunks.get_block(IVec3::new(x, y, z));
                assert!(block.is_none_or(|b| !is_liquid(b)) || x != 0, "{x} {y} {z}");
            }
        }
        let walls = [-4, 4].map(|x| world_map.chunks.get_block(IVec3::new(x, 9, -30)));
        for wall in walls {
            assert_eq!(wall.map(|b| b.id), Some(BlockId::HewnStone));
        }
    }

    #[test]
    fn a_chest_in_the_way_is_left_where_it_is() {
        let mut world_map = railway(|_| 8, -48);
        let at = IVec3::new(0, 9, -30);
        let chest = BlockData::new(BlockId::Chest, BlockDirection::Front);
        world_map.chunks.set_block(at, chest);
        assert!(is_kept(&world_map.chunks, at));
        let column = Column {
            x: 0,
            z: -30,
            y: 8.0,
            along: 30.0,
            aside: 0.0,
        };
        build(&mut world_map.chunks, &column);
        assert_eq!(
            world_map.chunks.get_block(at).map(|b| b.id),
            Some(BlockId::Chest)
        );
    }
}
