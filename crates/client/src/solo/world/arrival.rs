//! Where a player taken to a place `/locate` found arrives: a cell to stand in near it, in the
//! chunks as the world generates them. What players built there since is not seen.

use std::sync::LazyLock;

use bevy::math::{IVec2, IVec3, Vec3Swizzles};
use shared::world::{global_block_to_chunk_pos, well_surface, BiomeId, BlockId, ChunkMap, SkyWell};

use super::generation::caverns::CaveBiome;
use super::generation::WorldGenerator;
use crate::solo::mob::path::{cell_at, Cell};

/// How far from a place a cell to stand in is looked for, along each axis.
const REACH: i32 = 8;
/// How many places of a cave biome are tried for one with a gallery near.
const CAVE_TRIES: usize = 32;
/// How high over its bed the surface of a water is looked for.
const DEEPEST_WATER: i32 = 256;

/// A ground cell in the column `(x, z)` that does not hurt to stand on, as the world generates.
fn firm_ground(generator: &WorldGenerator, chunks: &mut ChunkMap, x: i32, z: i32) -> Option<i32> {
    let height = generator.terrain().column_shape(x, z).height;
    let pos = IVec3::new(x, height, z);
    let chunk_pos = global_block_to_chunk_pos(&pos);
    if !chunks.is_chunk_loaded(chunk_pos) {
        chunks.insert_chunk(chunk_pos, generator.generate_chunk(chunk_pos));
    }
    (cell_at(chunks, pos) == Cell::Solid
        && cell_at(chunks, pos + IVec3::Y) == Cell::Open
        && chunks.get_block(pos).is_some_and(|block| {
            !matches!(
                block.id,
                BlockId::Cactus | BlockId::Campfire | BlockId::Magma
            )
        }))
    .then_some(height)
}

/// A cell on the rim of a well: the nearest column around `at` that is not lowered, on ground.
fn rim_stand(
    at: IVec2,
    lowered: impl Fn(i32, i32) -> bool,
    mut firm: impl FnMut(i32, i32) -> Option<i32>,
) -> Option<IVec3> {
    const REACH: i32 = 64;
    for radius in 0..=REACH {
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                if dx.abs() != radius && dz.abs() != radius {
                    continue;
                }
                let (x, z) = (at.x + dx, at.y + dz);
                if lowered(x, z) {
                    continue;
                }
                if let Some(height) = firm(x, z) {
                    return Some(IVec3::new(x, height, z));
                }
            }
        }
    }
    None
}

/// The cells looked at around `at`, the nearest first.
fn cells_around(at: IVec3) -> impl Iterator<Item = IVec3> {
    static OFFSETS: LazyLock<Vec<IVec3>> = LazyLock::new(|| {
        let low = IVec3::splat(-REACH);
        let side = 2 * REACH + 1;
        let mut offsets: Vec<IVec3> = (0..side.pow(3))
            .map(|i| low + IVec3::new(i % side, i / side % side, i / side.pow(2)))
            .collect();
        offsets.sort_by_key(|offset| offset.length_squared());
        offsets
    });
    OFFSETS.iter().map(move |&offset| at + offset)
}

/// The chunks around the places looked at, generated as they are read.
pub struct Arrivals<'a> {
    generator: &'a WorldGenerator,
    chunks: ChunkMap,
}

impl<'a> Arrivals<'a> {
    pub fn new(generator: &'a WorldGenerator) -> Self {
        Self {
            generator,
            chunks: ChunkMap::default(),
        }
    }

    fn load(&mut self, pos: IVec3) {
        let chunk = global_block_to_chunk_pos(&pos);
        if !self.chunks.is_chunk_loaded(chunk) {
            self.chunks
                .insert_chunk(chunk, self.generator.generate_chunk(chunk));
        }
    }

    fn cell(&mut self, pos: IVec3) -> Cell {
        self.load(pos);
        cell_at(&self.chunks, pos)
    }

    /// Whether there is water in `pos`, the plants that grow in it included.
    fn wet(&mut self, pos: IVec3) -> bool {
        self.load(pos);
        self.chunks
            .get_block(pos)
            .is_some_and(|block| block.id.is_watery())
    }

    /// Whether a player has room with its feet in `feet`, on ground that does not hurt.
    fn stands(&mut self, feet: IVec3) -> bool {
        let ground = feet - IVec3::Y;
        self.cell(feet) == Cell::Open
            && self.cell(feet + IVec3::Y) == Cell::Open
            && !self.wet(feet)
            && !self.wet(feet + IVec3::Y)
            && self.cell(ground) == Cell::Solid
            && self.chunks.get_block(ground).is_some_and(|block| {
                !matches!(
                    block.id,
                    BlockId::Cactus | BlockId::Campfire | BlockId::Magma
                )
            })
    }

    /// Whether a player has room with its feet in `feet`, in water or out of it.
    fn swims(&mut self, feet: IVec3) -> bool {
        [feet, feet + IVec3::Y]
            .into_iter()
            .all(|pos| self.cell(pos) == Cell::Open || self.wet(pos))
    }

    /// The cell nearest to `at` a player stands in, among those `allowed`.
    fn near(&mut self, at: IVec3, allowed: impl Fn(IVec3) -> bool) -> Option<IVec3> {
        cells_around(at).find(|&feet| self.stands(feet) && allowed(feet))
    }

    /// On the surface by the column `at`, within `biome` when there is one; afloat where water
    /// covers the land.
    pub fn on_the_surface(&mut self, at: IVec2, biome: Option<BiomeId>) -> Option<IVec3> {
        let generator = self.generator;
        let terrain = generator.terrain();
        let bed = IVec3::new(at.x, terrain.column_shape(at.x, at.y).height, at.y);
        let depth = (1..DEEPEST_WATER)
            .take_while(|&up| self.wet(bed + IVec3::Y * up))
            .count() as i32;
        let surface = bed + IVec3::Y * (depth + 1);
        // never in a cave under the surface
        let on_the_land = |feet: IVec3| {
            let shape = terrain.column_shape(feet.x, feet.z);
            feet.y > shape.height && biome.is_none_or(|biome| shape.biome == biome)
        };
        self.near(surface, on_the_land).or_else(|| {
            let afloat = surface - IVec3::Y;
            (depth > 0 && self.swims(afloat)).then_some(afloat)
        })
    }

    /// By `at`, a cell of a structure; in the water for one that lies there.
    pub fn beside(&mut self, at: IVec3, sunken: bool) -> Option<IVec3> {
        if !sunken {
            return self.near(at, |_| true);
        }
        cells_around(at).find(|&feet| self.swims(feet))
    }

    /// In a gallery of `biome`, by one of its `places`, the nearest first.
    pub fn in_a_cave(
        &mut self,
        biome: CaveBiome,
        places: impl Iterator<Item = IVec3>,
    ) -> Option<IVec3> {
        let caverns = self.generator.caverns();
        places
            .take(CAVE_TRIES)
            .find_map(|place| self.near(place, |feet| caverns.biome_at(feet) == Some(biome)))
    }

    /// By `at`, a place of a mod: at the rim of the well it is over, of those of `wells`, else
    /// on the nearest ground, else where the mod says.
    pub fn at_a_place_of_a_mod(&mut self, at: IVec3, wells: &[SkyWell]) -> IVec3 {
        let lowered = |x, z| well_surface(wells, x, z).is_some();
        let rim = lowered(at.x, at.z).then(|| {
            let mut chunks = Default::default();
            rim_stand(at.xz(), lowered, |x, z| {
                firm_ground(self.generator, &mut chunks, x, z)
            })
        });
        match rim.flatten() {
            Some(ground) => ground + IVec3::Y,
            None => self.near(at, |_| true).unwrap_or(at),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::generation::dungeon::DungeonKind;
    use super::*;

    /// The bug caught: a player sent into the rock, under the ground or into a chest.
    #[test]
    fn a_player_has_room_where_it_arrives() {
        let generator = WorldGenerator::new(42);
        let mut arrivals = Arrivals::new(&generator);
        for biome in CaveBiome::ALL {
            let places = generator
                .caverns()
                .nearest(biome, IVec2::ZERO, 2048, |at| at);
            let at = arrivals.in_a_cave(biome, places);
            let at = at.unwrap_or_else(|| panic!("no gallery of {biome:?}"));
            assert!(arrivals.stands(at), "{biome:?} {at}");
            assert_eq!(generator.caverns().biome_at(at), Some(biome));
        }
        for kind in DungeonKind::ALL {
            let sites: Vec<IVec3> = (-12..12)
                .flat_map(|x| (-12..12).map(move |z| IVec2::new(x, z)))
                .filter_map(|region| generator.dungeon_site(kind, region))
                .map(|site| site.door)
                .take(8)
                .collect();
            assert!(!sites.is_empty(), "{kind:?}");
            let sunken = kind == DungeonKind::SunkenCity;
            for door in sites {
                let at = arrivals.beside(door + IVec3::Y, sunken);
                assert!(at.is_some(), "{kind:?} {door}");
            }
        }
        let wrecks: Vec<IVec3> = (-12..12)
            .flat_map(|x| (-12..12).map(move |z| IVec2::new(x, z)))
            .filter_map(|region| generator.wreck(region))
            .map(|wreck| wreck.chest)
            .take(8)
            .collect();
        assert!(!wrecks.is_empty());
        for chest in wrecks {
            let at = arrivals.beside(chest, true);
            assert!(at.is_some_and(|at| at != chest), "{chest} {at:?}");
        }
    }

    /// The bug caught: a player sent to the sea floor, or in a cave under the column.
    #[test]
    fn a_player_arrives_over_the_land_and_over_the_sea() {
        let generator = WorldGenerator::new(42);
        let mut arrivals = Arrivals::new(&generator);
        let (mut ashore, mut afloat) = (0, 0);
        for at in (0..40).map(|i| IVec2::new(i * 97 - 2000, i * 61 - 1200)) {
            let Some(feet) = arrivals.on_the_surface(at, None) else {
                continue;
            };
            let bed = generator.terrain().column_shape(feet.x, feet.z).height;
            assert!(feet.y > bed, "{at}: {feet} under {bed}");
            if arrivals.wet(feet) {
                afloat += 1;
                assert!(!arrivals.wet(feet + IVec3::Y), "{at}: {feet} under water");
            } else {
                ashore += 1;
            }
        }
        // nearly everywhere, and both
        assert!(ashore + afloat > 35, "{ashore} ashore, {afloat} afloat");
        assert!(ashore > 0 && afloat > 0, "{ashore} ashore, {afloat} afloat");
    }
}
