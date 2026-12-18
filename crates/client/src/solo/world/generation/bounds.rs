//! The Bounds: what stands at the eight corners of a round world, where three sheets meet round
//! a point and no body may come near (`Sheets::corner`). In the middle of a deep sea, pillars of
//! basalt packed as they cooled rise by steps to a crown of obsidian, with light in the clefts
//! between the highest; a few broken ones stand in the water around.
//!
//! The land round a corner is a cone: three quarters of a turn, one a sheet. The pillars are
//! laid out on it by how far from the corner they are and how far round, and those of the three
//! quarters are the same: so the one a seam cuts in two is whole from both of its sides.

use std::f32::consts::{FRAC_PI_2, PI};

use bevy::math::DVec3;
use bevy::prelude::*;
use shared::world::{
    depths::Underground, BlockData, BlockDirection, BlockId, Chunk, Sheets, SEA_LEVEL,
};
use shared::CHUNK_SIZE;

use super::PositionRandom;

/// How wide a pillar is, about.
const PILLAR: f32 = 13.0;
/// The height of the crown, and how far from the corner the pillars that reach it stand at most:
/// they cover the cylinder the bodies are kept out of.
const TOP: i32 = 360;
const CROWN: f32 = 36.0;
/// How far from the corner the rock meets the sea, and how far the last broken pillar stands.
const SHORE: f32 = 128.0;
const REACH: f32 = 210.0;
/// The pillars nearer than this to the corner are of obsidian.
const OBSIDIAN: f32 = 58.0;
/// One pillar in this many stands beyond the shore.
const STUMPS: u64 = 5;
/// How wide the clefts light shows in are, and the height it shows from.
const CLEFT: f32 = 1.1;
const LIGHT_FROM: i32 = 200;
/// The light of a cleft goes by lengths of this many blocks.
const LIGHT_RUN: i32 = 11;

const SALT_ROUND: u64 = 0x600;
const SALT_ALONG: u64 = 0x601;
const SALT_HEIGHT: u64 = 0x602;
const SALT_STUMP: u64 = 0x603;
const SALT_LIGHT: u64 = 0x604;

/// The pillars round one corner of a round world.
pub(super) struct Bounds<'a> {
    land: &'a Sheets,
    seed: u32,
}

/// A pillar: which one it is round its corner, and its highest block, if it stands at all.
#[derive(Clone, Copy)]
struct Pillar {
    key: [i32; 3],
    from_corner: f32,
    top: Option<i32>,
}

/// What the Bounds make of a column: the pillar it is in, and the lower one beyond the cleft it
/// is at the edge of.
pub(super) struct Rock {
    pillar: Pillar,
    pub(super) top: i32,
    cleft: Option<Pillar>,
}

impl<'a> Bounds<'a> {
    /// Those that may stand in the chunk whose lowest column is `origin`.
    pub(super) fn near(land: &'a Sheets, seed: u32, origin: IVec2) -> Option<Self> {
        let middle = origin.as_vec2() + CHUNK_SIZE as f32 / 2.0;
        let (gap, _) = land.corner_gap(middle.x, middle.y);
        (gap < REACH + 2.0 * PILLAR + CHUNK_SIZE as f32).then_some(Self { land, seed })
    }

    /// The pillar number `along` of the ring `ring` of a quarter of the corner `corner`, with
    /// how far round it stands.
    fn pillar(&self, corner: i32, ring: i32, along: i32) -> (Pillar, f32) {
        let middle = ring as f32 + 0.5;
        let count = (middle * FRAC_PI_2).round().max(1.0) as i32;
        let key = [corner, ring, along.rem_euclid(count)];
        let random = PositionRandom {
            seed: self.seed,
            coords: key,
        };
        let jitter = |salt| (random.unit(salt) - 0.5) * 0.6;
        let from_corner = (middle + jitter(SALT_ALONG)) * PILLAR;
        let round = (along as f32 + 0.5 + jitter(SALT_ROUND)) / count as f32 * FRAC_PI_2;
        let top = if from_corner < CROWN {
            Some(TOP)
        } else if from_corner < SHORE {
            let down = (from_corner - CROWN) / (SHORE - CROWN);
            let high = (TOP - SEA_LEVEL) as f32 * (1.0 - down).powf(1.5);
            let uneven = 1.0 + (random.unit(SALT_HEIGHT) - 0.5) * 0.45;
            Some(SEA_LEVEL + (high * uneven).min((TOP - SEA_LEVEL) as f32) as i32)
        } else {
            (from_corner < REACH && random.below(SALT_STUMP, STUMPS) == 0)
                .then(|| SEA_LEVEL - 6 + random.below(SALT_HEIGHT, 24))
        };
        let pillar = Pillar {
            key,
            from_corner,
            top,
        };
        (pillar, round)
    }

    /// The rock of the column `(x, z)`, which is on a sheet: read at its middle.
    pub(super) fn rock(&self, x: i32, z: i32) -> Option<Rock> {
        let (pillar, cleft) = self.pillars_at(x as f32 + 0.5, z as f32 + 0.5)?;
        Some(Rock {
            top: pillar.top?,
            pillar,
            cleft,
        })
    }

    /// The pillar the place `(x, z)` of a sheet is in, standing or not, and the one beyond the
    /// cleft when it is at the edge of one; `None` far from the corners.
    fn pillars_at(&self, x: f32, z: f32) -> Option<(Pillar, Option<Pillar>)> {
        let (gap, from) = self.land.corner_gap(x, z);
        if gap > REACH + PILLAR {
            return None;
        }
        // the corners of the sheets, of which three are one, by the way to them from the middle
        let corner = self
            .land
            .out(f64::from(x), f64::from(z))
            .cmpgt(DVec3::ZERO)
            .bitmask() as i32;
        let round = from.z.atan2(from.x).rem_euclid(FRAC_PI_2);
        // the nearest pillar, and the next
        let (mut first, mut second) = ((f32::MAX, None), (f32::MAX, None));
        let ring = (gap / PILLAR) as i32;
        for ring in (ring - 2).max(0)..=ring + 2 {
            let count = ((ring as f32 + 0.5) * FRAC_PI_2).round().max(1.0);
            let along = (round / FRAC_PI_2 * count).floor() as i32;
            for along in along - 2..=along + 2 {
                let (pillar, at) = self.pillar(corner, ring, along);
                let turn = (at - round).abs();
                // straight over the cone, or by its tip
                let away = if turn < PI {
                    let d = pillar.from_corner;
                    (gap * gap + d * d - 2.0 * gap * d * turn.cos())
                        .max(0.0)
                        .sqrt()
                } else {
                    gap + pillar.from_corner
                };
                if away < first.0 {
                    second = first;
                    first = (away, Some(pillar));
                } else if away < second.0 {
                    second = (away, Some(pillar));
                }
            }
        }
        let cleft = second.1.filter(|_| second.0 - first.0 < CLEFT);
        Some((first.1?, cleft))
    }

    /// Places what of the Bounds lies in the chunk at `chunk_pos`, over all that is there but
    /// the bedrock.
    pub(super) fn place(&self, chunk: &mut Chunk, chunk_pos: IVec3, underground: Underground) {
        let origin = chunk_pos * CHUNK_SIZE;
        if origin.y > TOP || origin.y + CHUNK_SIZE <= underground.bottom() {
            return;
        }
        shared::perf_scope!("server.worldgen.bounds");
        for x in 0..CHUNK_SIZE {
            for z in 0..CHUNK_SIZE {
                let Some(rock) = self.rock(origin.x + x, origin.z + z) else {
                    continue;
                };
                let cells = chunk.cells_mut();
                for y in origin.y..=rock.top.min(origin.y + CHUNK_SIZE - 1) {
                    let local = IVec3::new(x, y - origin.y, z);
                    let cell = &mut cells[Chunk::index(local).expect("in the chunk")];
                    if cell.is_none_or(|block| block.id != BlockId::Bedrock) {
                        let block = rock.block(self.seed, y);
                        *cell = Some(BlockData::new(block, BlockDirection::Front));
                    }
                }
            }
        }
        chunk.pack();
    }
}

impl Rock {
    fn block(&self, seed: u32, y: i32) -> BlockId {
        let lit = y >= LIGHT_FROM
            && self.cleft.is_some_and(|beyond| {
                // where the pillar beyond the cleft is lower, the cleft is open
                let mut coords = self.pillar.key;
                coords[0] = coords[0] * 8 + y.div_euclid(LIGHT_RUN) * 64;
                let random = PositionRandom { seed, coords };
                beyond.top.is_none_or(|top| top < y) && random.below(SALT_LIGHT, 3) == 0
            });
        if lit {
            BlockId::Glowcrystal
        } else if self.pillar.from_corner < OBSIDIAN {
            BlockId::Obsidian
        } else {
            BlockId::Basalt
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solo::world::generation::WorldGenerator;
    use shared::world::WorldGenSettings;

    const HARD: [BlockId; 3] = [BlockId::Bedrock, BlockId::Obsidian, BlockId::Glowcrystal];

    /// The corners of the sheets, and the way from each into its sheet.
    fn corners(land: &Sheets) -> Vec<(IVec2, IVec2)> {
        let half = land.half();
        (0..6)
            .flat_map(|face| {
                [(-1, -1), (-1, 1), (1, -1), (1, 1)].map(|(x, z)| {
                    let way = IVec2::new(x, z);
                    (land.centre(face) + way * half, -way)
                })
            })
            .collect()
    }

    #[test]
    fn the_rock_of_the_bounds_is_one_from_both_sides_of_an_edge() {
        let land = WorldGenSettings::default().land().expect("a round world");
        let bounds = Bounds {
            land: &land,
            seed: 42,
        };
        for (corner, way) in corners(&land) {
            for along in 0..REACH as i32 {
                // a hair on each side of the edge
                let edge = corner.as_vec2() + way.as_vec2() * Vec2::new(along as f32 + 0.5, 0.0);
                let hair = Vec2::new(0.0, way.y as f32 * 0.01);
                let (within, past) = (edge + hair, edge - hair);
                let seam = land.seam(past.x, past.y).expect("past the edge");
                let there = seam.point(Vec3::new(past.x, 0.0, past.y));
                let (here, there) = (
                    bounds.pillars_at(within.x, within.y).expect("near"),
                    bounds.pillars_at(there.x, there.z).expect("near"),
                );
                // in a cleft along the edge, the hair is enough to change pillars
                if here.1.is_none() {
                    assert_eq!(here.0.key, there.0.key, "{along} from {corner}");
                }
            }
        }
    }

    #[test]
    fn nothing_but_rock_is_where_no_body_may_come_up_to_the_top_of_the_bounds() {
        let generator = WorldGenerator::new(42);
        let land = *generator.terrain().land().expect("a round world");
        let bottom = generator.underground().bottom();
        for (corner, way) in corners(&land).into_iter().step_by(5) {
            let chunk = (corner + (way - 1) / 2).div_euclid(IVec2::splat(CHUNK_SIZE));
            for y in (bottom.div_euclid(CHUNK_SIZE)..=TOP.div_euclid(CHUNK_SIZE)).step_by(3) {
                for (dx, dz) in [(0, 0), (1, 0), (0, 1)] {
                    let at = chunk + way * IVec2::new(dx, dz);
                    let pos = IVec3::new(at.x, y, at.y);
                    let made = generator.generate_chunk(pos);
                    assert!(generator.chunk_animals(pos).is_empty());
                    for x in 0..CHUNK_SIZE {
                        for z in 0..CHUNK_SIZE {
                            let cell = pos * CHUNK_SIZE + IVec3::new(x, 0, z);
                            let (gap, _) =
                                land.corner_gap(cell.x as f32 + 0.5, cell.z as f32 + 0.5);
                            for y in 0..CHUNK_SIZE.min(TOP + 1 - cell.y) {
                                let block = made.get(IVec3::new(x, y, z));
                                assert!(
                                    gap > land.corner
                                        || block.is_some_and(|b| HARD.contains(&b.id)),
                                    "{cell} + {y}: {block:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}
