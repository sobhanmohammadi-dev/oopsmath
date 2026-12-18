//! What is too large for a single column of a cave: the spires and the pillars of rock, the
//! sheaves of crystal, the giant lumecaps, the bushes and the steps of basalt. Each grows from
//! an anchor, a cell of a floor or of a roof drawn on a grid of the world, and is written by
//! each chunk it reaches: all of it depends on the seed, the anchor and the caves around it.

use std::f32::consts::TAU;

use bevy::prelude::*;
use shared::world::{BlockData, BlockId, Chunk};
use shared::CHUNK_SIZE;

use super::region::Region;
use super::{block, cell_random, turned, CaveBiome, Caverns, Crystal, PositionRandom, Spire};

/// The side of the squares of the grid, each with the column of an anchor for each of the caves
/// one over the other.
const GRID: i32 = 6;
/// How far from its anchor a formation reaches, across and up.
const REACH: i32 = 6;
const REACH_Y: i32 = 16;
/// How far over a floor, or under a roof, the rock is looked for: no formation is longer.
const MOST_ROOM: i32 = 14;

const SALT_GRID: u64 = 0x4130;
const SALT_KIND: u64 = 0x4140;

/// What a formation is grown with: where it starts, whether it hangs, and the room it has.
struct Anchor {
    /// The rock it grows from.
    root: IVec3,
    /// +1 from a floor, -1 from a roof.
    up: i32,
    /// The air between the two, up to `MOST_ROOM`, and whether rock closes it there.
    room: i32,
    closed: bool,
    random: PositionRandom<3>,
}

impl Anchor {
    /// A number from `low` to `high`, its own for each `salt`.
    fn between(&self, salt: u64, low: f32, high: f32) -> f32 {
        low + (high - low) * self.random.unit(SALT_KIND + 16 + salt)
    }
}

/// The chunk being dressed, which a formation is written in where it meets it.
struct Canvas<'a, 'r> {
    region: &'a mut Region<'r>,
    chunk: &'a mut Chunk,
    origin: IVec3,
}

impl Canvas<'_, '_> {
    fn local(&self, pos: IVec3) -> Option<IVec3> {
        let local = pos - self.origin;
        Chunk::contains(local).then_some(local)
    }

    /// Puts `what` in the air of the caves at `pos`, in the place of what hangs or stands there.
    fn put(&mut self, pos: IVec3, what: BlockData) {
        if let Some(local) = self.local(pos) {
            if self.region.air(pos) {
                self.chunk.set(local, what);
            }
        }
    }

    /// As `put`, also through the lava of the lakes.
    fn sink(&mut self, pos: IVec3, what: BlockData) {
        if let Some(local) = self.local(pos) {
            if self.region.carved(pos) {
                self.chunk.set(local, what);
            }
        }
    }

    /// Puts `what` at `pos` and on from there toward `-up` while there is air, so that a wide
    /// foot rests on the steps of an uneven floor.
    fn foot(&mut self, pos: IVec3, up: i32, what: BlockData) {
        for d in 0..4 {
            let cell = pos - IVec3::Y * up * d;
            if self.local(cell.with_y(self.origin.y)).is_none() || !self.region.air(cell) {
                break;
            }
            self.put(cell, what);
        }
    }

    /// Puts `what` under a stem in the place of the pool there, if any.
    fn plug(&mut self, root: IVec3, what: BlockData) {
        for pos in [root, root - IVec3::Y] {
            if let Some(local) = self.local(pos) {
                let wet = |b: &BlockData| matches!(b.id, BlockId::Water | BlockId::Lava);
                if !self.region.carved(pos) && self.chunk.get(local).is_some_and(wet) {
                    self.chunk.set(local, what);
                }
            }
        }
    }
}

/// The offsets across within `reach` of the middle.
fn around(reach: i32) -> impl Iterator<Item = (i32, i32)> {
    (-reach..=reach).flat_map(move |x| (-reach..=reach).map(move |z| (x, z)))
}

fn away(x: i32, z: i32) -> f32 {
    ((x * x + z * z) as f32).sqrt()
}

impl Caverns {
    /// Writes in the chunk at `chunk_pos` the formations that reach it.
    pub(super) fn form(&self, region: &mut Region, seed: u32, chunk_pos: IVec3, chunk: &mut Chunk) {
        let origin = chunk_pos * CHUNK_SIZE;
        let mut canvas = Canvas {
            region,
            chunk,
            origin,
        };
        let squares = |low: i32| {
            (low - REACH - GRID + 1).div_euclid(GRID)..=(low + CHUNK_SIZE + REACH).div_euclid(GRID)
        };
        for gx in squares(origin.x) {
            for gz in squares(origin.z) {
                let square = cell_random(seed, IVec3::new(gx, 0, gz));
                let column = IVec3::new(
                    gx * GRID + square.below(SALT_GRID, GRID as u64),
                    0,
                    gz * GRID + square.below(SALT_GRID + 1, GRID as u64),
                );
                let apart = (column - origin).max(origin + CHUNK_SIZE - 1 - column);
                if apart.x.max(apart.z) > CHUNK_SIZE - 1 + REACH {
                    continue;
                }
                // each lies whole on one sheet of a round world: past an edge the grid is another
                let near = |by: i32| column.xz() + by * (REACH + 1);
                if self.land.is_some_and(|land| !land.keeps(near(-1), near(1))) {
                    continue;
                }
                let mut inside = canvas.region.carved(column.with_y(origin.y - REACH_Y - 1));
                for y in origin.y - REACH_Y..origin.y + CHUNK_SIZE + REACH_Y {
                    let pos = column.with_y(y);
                    let carved = canvas.region.carved(pos);
                    if carved != inside {
                        // a floor under `pos`, or the roof `pos`
                        let (root, up) = if carved {
                            (pos - IVec3::Y, 1)
                        } else {
                            (pos, -1)
                        };
                        self.grow(&mut canvas, seed, root, up);
                    }
                    if y == canvas.region.lava_level() && carved {
                        self.rise_from_the_lava(&mut canvas, seed, pos);
                    }
                    inside = carved;
                }
            }
        }
    }

    /// The formation of the anchor `root`, if it has one.
    fn grow(&self, canvas: &mut Canvas, seed: u32, root: IVec3, up: i32) {
        // the lakes have their own, and the mouths of the caves none
        if root.y <= canvas.region.lava_level()
            || root.y > super::UPPER_TOP
            || !canvas.region.is_deep_enough(root)
        {
            return;
        }
        let room = (1..=MOST_ROOM)
            .find(|&d| !canvas.region.air(root + IVec3::Y * up * d))
            .map_or(MOST_ROOM, |d| d - 1);
        let anchor = Anchor {
            root,
            up,
            room,
            closed: room < MOST_ROOM && !canvas.region.carved(root + IVec3::Y * up * (room + 1)),
            random: cell_random(seed, root),
        };
        if room < 4 {
            return;
        }
        let kind = anchor.random.unit(SALT_KIND);
        let b = &self.blocks;
        match self.biome_at(root) {
            Some(CaveBiome::Lush) if up > 0 => {
                if kind < 0.42 && room >= 6 {
                    self.lumecap(canvas, &anchor);
                } else if kind < 0.7 {
                    self.bush(canvas, &anchor);
                }
            }
            Some(CaveBiome::Lush) => {}
            Some(CaveBiome::Crystal) => {
                if kind < if up > 0 { 0.6 } else { 0.4 } {
                    self.crystals(canvas, &anchor, self.crystal(root));
                }
            }
            Some(CaveBiome::Basalt) => {
                if kind < 0.7 {
                    self.steps(canvas, &anchor, &b.basalt);
                }
            }
            Some(CaveBiome::Limestone) => {
                if up > 0 && anchor.closed && kind < 0.3 {
                    self.pillar(canvas, &anchor, &b.limestone, 2.6);
                } else if kind < 0.8 {
                    self.spire(canvas, &anchor, &b.limestone, 2.6);
                }
            }
            Some(CaveBiome::Glowworm) => {
                if up > 0 && kind < 0.22 {
                    self.spire(canvas, &anchor, &b.stone, 1.7);
                }
            }
            None => {
                let rock = self.plain_spire(root);
                if up > 0 && anchor.closed && room <= 10 && kind < 0.1 {
                    self.pillar(canvas, &anchor, rock, 1.8);
                } else if kind < 0.3 {
                    self.spire(canvas, &anchor, rock, 1.9);
                }
            }
        }
    }

    /// A spire of rock, wide where it leaves the rock and ending in a thin tip.
    fn spire(&self, canvas: &mut Canvas, anchor: &Anchor, rock: &Spire, widest: f32) {
        let longest = (anchor.room - 2).min(12) as f32;
        let length = anchor.between(0, 3.0, longest.max(3.0)).round() as i32;
        let radius = anchor.between(1, 0.8, widest) * (length as f32 / 9.0).clamp(0.5, 1.0);
        for i in 0..length {
            let middle = anchor.root + IVec3::Y * anchor.up * (i + 1);
            let left = length - i;
            let reach = radius * (1.0 - i as f32 / length as f32).powf(1.35);
            if left > 3 && reach >= 0.65 {
                for (x, z) in around(reach.ceil() as i32) {
                    let cell = middle + IVec3::new(x, 0, z);
                    let rough = cell_random(anchor.random.seed, cell).unit(SALT_KIND + 1);
                    if away(x, z) + 0.35 * rough > reach + 0.2 && (x, z) != (0, 0) {
                        continue;
                    }
                    if i == 0 {
                        canvas.foot(cell, anchor.up, block(rock.rock));
                    } else {
                        canvas.put(cell, block(rock.rock));
                    }
                }
            } else {
                let piece = match left {
                    1 => rock.tip,
                    2 => rock.body,
                    _ => rock.base,
                };
                canvas.put(middle, block(piece));
            }
        }
        if anchor.up > 0 {
            canvas.plug(anchor.root, block(rock.rock));
        }
    }

    /// A pillar from a floor to the roof over it, drawn in at its waist.
    fn pillar(&self, canvas: &mut Canvas, anchor: &Anchor, rock: &Spire, widest: f32) {
        let radius = anchor.between(0, 1.2, widest);
        let waist = anchor.between(1, 0.25, 0.6);
        for i in 1..=anchor.room {
            let middle = anchor.root + IVec3::Y * i;
            // from -1 at the floor to 1 at the roof
            let t = 2.0 * (i as f32 - 0.5) / anchor.room as f32 - 1.0;
            let reach = radius * (waist + (1.0 - waist) * t * t);
            for (x, z) in around(reach.ceil() as i32) {
                let cell = middle + IVec3::new(x, 0, z);
                let rough = cell_random(anchor.random.seed, cell).unit(SALT_KIND + 1);
                if away(x, z) + 0.35 * rough > reach + 0.2 && (x, z) != (0, 0) {
                    continue;
                }
                if i == 1 {
                    canvas.foot(cell, 1, block(rock.rock));
                } else if i == anchor.room {
                    canvas.foot(cell, -1, block(rock.rock));
                } else {
                    canvas.put(cell, block(rock.rock));
                }
            }
        }
        canvas.plug(anchor.root, block(rock.rock));
    }

    /// A sheaf of crystals that lean away from each other, a cluster at the tip of each.
    fn crystals(&self, canvas: &mut Canvas, anchor: &Anchor, crystal: &Crystal) {
        let longest = (anchor.room - 1).min(12) as f32;
        let tallest = anchor.between(0, 3.0, longest.max(3.0));
        let turn = anchor.between(1, 0.0, TAU);
        let count = 2 + anchor.random.below(SALT_KIND + 2, 3);
        for n in 0..count {
            let length = if n == 0 {
                tallest
            } else {
                tallest * anchor.between(4 + n as u64, 0.35, 0.65)
            };
            let length = length.round().max(2.0) as i32;
            let lean = if n == 0 {
                anchor.between(2, 0.0, 0.3)
            } else {
                anchor.between(8 + n as u64, 0.45, 0.8)
            };
            let way = Vec2::from_angle(turn + TAU * n as f32 / count as f32) * lean;
            let radius = if n == 0 && length > 6 { 1.35 } else { 0.8 };
            let mut tip = anchor.root;
            for i in 0..length {
                let at = way * i as f32;
                let middle = anchor.root
                    + IVec3::new(
                        at.x.round() as i32,
                        anchor.up * (i + 1),
                        at.y.round() as i32,
                    );
                if (middle - anchor.root).xz().abs().max_element() > REACH - 1 {
                    break;
                }
                let reach = radius * (1.0 - 0.6 * i as f32 / length as f32);
                for (x, z) in around(1) {
                    if away(x, z) <= reach {
                        let cell = middle + IVec3::new(x, 0, z);
                        if i == 0 {
                            canvas.foot(cell, anchor.up, block(crystal.block));
                        } else {
                            canvas.put(cell, block(crystal.block));
                        }
                    }
                }
                tip = middle;
            }
            let end = if anchor.up > 0 {
                crystal.cluster
            } else {
                crystal.hanging
            };
            canvas.put(
                tip + IVec3::Y * anchor.up,
                turned(end, &cell_random(anchor.random.seed, tip)),
            );
        }
    }

    /// A giant lumecap: a bent stem, and a cap that glows, its edge turned down.
    fn lumecap(&self, canvas: &mut Canvas, anchor: &Anchor) {
        let tallest = (anchor.room - 3).min(9) as f32;
        let height = anchor.between(0, 3.0, tallest.max(3.0)).round() as i32;
        let radius = match height {
            ..=3 => 2,
            4..=6 => 2 + anchor.random.below(SALT_KIND + 2, 2),
            _ => 3 + anchor.random.below(SALT_KIND + 2, 2),
        };
        let way = Vec2::from_angle(anchor.between(1, 0.0, TAU)) * anchor.between(2, 0.0, 1.9);
        let (stem, cap) = (self.blocks.lumecap_stem, self.blocks.lumecap_cap);
        let mut top = anchor.root;
        let mut last = IVec2::ZERO;
        for i in 1..=height {
            let t = i as f32 / height as f32;
            let bend = (way * t * t).round().as_ivec2();
            let middle = anchor.root + IVec3::new(bend.x, i, bend.y);
            canvas.put(middle, block(stem));
            if bend != last {
                // no gap where it bends
                canvas.put(anchor.root + IVec3::new(last.x, i, last.y), block(stem));
                canvas.put(anchor.root + IVec3::new(bend.x, i, last.y), block(stem));
            }
            last = bend;
            top = middle;
        }
        canvas.plug(anchor.root, block(stem));
        let top = top + IVec3::Y;
        let mut disc = |y: i32, from: f32, to: f32| {
            for (x, z) in around(to.ceil() as i32) {
                let d = away(x, z);
                if d <= to + 0.3 && d > from {
                    canvas.put(top + IVec3::new(x, y, z), block(cap));
                }
            }
        };
        let r = radius as f32;
        disc(0, -1.0, r);
        disc(1, -1.0, r - 1.0);
        if radius >= 3 {
            disc(-1, r - 0.7, r);
            disc(2, -1.0, r - 2.0);
        }
    }

    /// A round bush in flower on the moss.
    fn bush(&self, canvas: &mut Canvas, anchor: &Anchor) {
        let reach = anchor.between(0, 0.9, 2.1);
        for (x, z) in around(2) {
            for y in 0..2 {
                let cell = anchor.root + IVec3::new(x, y + 1, z);
                let rough = cell_random(anchor.random.seed, cell).unit(SALT_KIND + 1);
                if away(x, z) + y as f32 * 0.9 + 0.5 * rough <= reach + 0.2 {
                    if y == 0 {
                        canvas.foot(cell, 1, block(self.blocks.blossom_bush));
                    } else {
                        canvas.put(cell, block(self.blocks.blossom_bush));
                    }
                }
            }
        }
        canvas.plug(anchor.root, block(BlockId::Moss));
    }

    /// Columns of basalt side by side, each cut at its own height, higher toward the middle.
    fn steps(&self, canvas: &mut Canvas, anchor: &Anchor, rock: &Spire) {
        let highest = anchor.between(0, 1.5, ((anchor.room - 2).min(9) as f32).max(1.5));
        let reach = anchor.between(1, 1.6, 4.4);
        for (x, z) in around(4) {
            let column = anchor.root + IVec3::new(x, 0, z);
            let rough = cell_random(anchor.random.seed, column).unit(SALT_KIND + 1);
            let share = 1.0 - away(x, z) / (reach + 0.6);
            if share <= 0.0 {
                continue;
            }
            let height = (highest * share.powf(0.7) * (0.55 + 0.65 * rough)).round() as i32;
            for i in 1..=height {
                let cell = column + IVec3::Y * anchor.up * i;
                if i == 1 {
                    canvas.foot(cell, anchor.up, block(rock.rock));
                } else {
                    canvas.put(cell, block(rock.rock));
                }
            }
        }
        if anchor.up > 0 {
            canvas.plug(anchor.root, block(rock.rock));
        }
    }

    /// What stands in a lake of lava at `surface`: a pillar of basalt up to a roof that is low
    /// enough, or a stump of broken columns.
    fn rise_from_the_lava(&self, canvas: &mut Canvas, seed: u32, surface: IVec3) {
        let random = cell_random(seed, surface);
        let kind = random.unit(SALT_KIND);
        if kind > 0.3 {
            return;
        }
        let basalt = block(self.blocks.basalt.rock);
        let room = (1..=MOST_ROOM).find(|&d| !canvas.region.carved(surface + IVec3::Y * d));
        let whole = kind < 0.14;
        let radius = 1.2 + 1.6 * random.unit(SALT_KIND + 3);
        for (x, z) in around(3) {
            let column = surface + IVec3::new(x, 0, z);
            let rough = cell_random(seed, column).unit(SALT_KIND + 1);
            let top = match room {
                Some(room) if whole => {
                    // broad at both ends
                    let d = away(x, z) + 0.4 * rough;
                    for y in 1..room + 3 {
                        let t = 2.0 * (y as f32 - 0.5) / room as f32 - 1.0;
                        if d <= radius * (0.55 + 0.45 * t * t) + 0.2 {
                            canvas.put(column + IVec3::Y * y, basalt);
                        }
                    }
                    if d <= radius + 0.2 {
                        0
                    } else {
                        continue;
                    }
                }
                _ => {
                    let share = 1.0 - away(x, z) / (radius + 0.6);
                    if share <= 0.0 {
                        continue;
                    }
                    let top = (4.5 * share * (0.4 + 0.8 * rough)).round() as i32;
                    for y in 1..=top {
                        canvas.put(column + IVec3::Y * y, basalt);
                    }
                    top.min(0)
                }
            };
            for y in -6..=top {
                canvas.sink(column + IVec3::Y * y, basalt);
            }
        }
    }
}
