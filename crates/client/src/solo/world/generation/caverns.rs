//! What the caves are dressed with. Five biomes: in the caves over height 0, halls of pale
//! limestone with tall spires and clear pools, and grottoes whose roofs hang with the threads of
//! glow-worms; under it, down to the lakes of lava, damp caves grown with moss, hanging vines and
//! giant glowing mushrooms, crystal caverns of three colours, and galleries of basalt split by
//! magma. Between them, plain rock with its own spires, patches and roots.
//!
//! Two slow 3D noises pick the biome of a cell, so a biome is a pure function of the seed and
//! the cell, and so is all it changes, whatever chunk asks: the skin of the rock next to the air
//! the caves carve (`Caves::carve`), what stands on a floor or hangs from a roof, cell by cell,
//! and the formations larger than that (`formations`), each grown from an anchor drawn on a grid
//! and written by each chunk it reaches.
//!
//! Each deep biome has its creature: the Mossback grazes the damp caves and the Shardling guards
//! the crystal caverns, born with their chunk; the Slagcrawler appears in the dark of the
//! galleries (`hostiles::spawn_kind`).

mod field;
mod formations;
mod region;

use std::f32::consts::TAU;

use bevy::prelude::*;
use shared::world::depths::Underground;
use shared::world::{BlockData, BlockDirection, BlockId, Chunk, MobKind, ServerMob, Sheets};
use shared::CHUNK_SIZE;

use super::super::caves::{CaveMask, Caves, Noise3};
use super::PositionRandom;
use field::Field;
pub(super) use region::CeilingOf;
use region::{Masks, Region};

/// The biomes of the caves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CaveBiome {
    /// Damp caves, grown with moss, vines and glowing mushrooms.
    Lush,
    /// Crystal caverns, which glow.
    Crystal,
    /// Galleries of basalt near the lava.
    Basalt,
    /// Halls of pale limestone, over height 0: spires, pillars and clear pools.
    Limestone,
    /// Grottoes lit by the threads of the glow-worms, over height 0.
    Glowworm,
}

impl CaveBiome {
    pub const ALL: [CaveBiome; 5] = [
        CaveBiome::Lush,
        CaveBiome::Crystal,
        CaveBiome::Basalt,
        CaveBiome::Limestone,
        CaveBiome::Glowworm,
    ];

    /// The name `/locate` takes and answers with.
    pub fn name(self) -> &'static str {
        match self {
            CaveBiome::Lush => "lush_caves",
            CaveBiome::Crystal => "crystal_caves",
            CaveBiome::Basalt => "basalt_galleries",
            CaveBiome::Limestone => "limestone_halls",
            CaveBiome::Glowworm => "glowworm_grottoes",
        }
    }

    pub fn from_name(name: &str) -> Option<CaveBiome> {
        Self::ALL.into_iter().find(|biome| biome.name() == name)
    }

    /// The heights it is looked for at (`Caverns::nearest`).
    fn heights(self) -> [i32; 3] {
        match self {
            CaveBiome::Limestone | CaveBiome::Glowworm => [10, 22, 34],
            _ => [-12, -30, -44],
        }
    }
}

/// The highest and the lowest cells the deep biomes change: under height 0, above the lakes.
pub const BIOMES_TOP: i32 = -1;
pub const BIOMES_BOTTOM: i32 = -56;
/// The highest cell of the biomes over height 0, and of any cave that is dressed.
pub const UPPER_TOP: i32 = 46;
/// The galleries of basalt lie below this height only, nearer the lava.
const BASALT_BELOW: i32 = -18;
/// Nothing is changed nearer than this under the surface: the mouths of the caves keep the
/// ground of their biome.
const UNDER_SURFACE: i32 = 7;

const WET_WAVELENGTH: f64 = 160.0;
const HEAT_WAVELENGTH: f64 = 192.0;
const WAVELENGTH_Y: f64 = 72.0;
/// The noises pick a biome beyond these values.
const LUSH_FROM: f64 = 0.28;
const CRYSTAL_BELOW: f64 = -0.32;
const BASALT_FROM: f64 = 0.3;
const GLOWWORM_FROM: f64 = 0.3;
const LIMESTONE_BELOW: f64 = -0.22;
/// The colour of the crystals of a cavern follows the noise of the heat: azure where it is low,
/// rose where it is high, violet in between.
const AZURE_BELOW: f64 = -0.12;
const ROSE_FROM: f64 = 0.14;

/// The noise of the patches of the rock's skin, and that of the veins of crystal and magma,
/// which run where it crosses zero.
const PATCH_WAVELENGTH: f64 = 11.0;
const VEIN_WAVELENGTH: f64 = 17.0;
/// The noise of where the pools lie.
const POOL_WAVELENGTH: f64 = 26.0;

const SALT_WET: u64 = 0x4100;
const SALT_HEAT: u64 = 0x4101;
const SALT_PATCH: u64 = 0x4102;
const SALT_VEIN: u64 = 0x4103;
const SALT_POOL: u64 = 0x4104;
const SALT_CELL: u64 = 0x4110;
const SALT_HANG: u64 = 0x4111;
const SALT_STAND: u64 = 0x4113;
const SALT_TURN: u64 = 0x4115;
const SALT_CREATURE: u64 = 0x4120;

/// How long what hangs in a single column may be, and what stands, in blocks.
const MAX_HANG: i32 = 6;
const MAX_STAND: i32 = 3;

/// The three pieces of a spire of one rock: where it leaves the rock, its body and its tip.
#[derive(Clone, Copy)]
struct Spire {
    rock: BlockId,
    base: BlockId,
    body: BlockId,
    tip: BlockId,
}

/// The crystal of one colour: the block, the cluster that stands and the one that hangs.
#[derive(Clone, Copy)]
struct Crystal {
    block: BlockId,
    cluster: BlockId,
    hanging: BlockId,
}

/// The blocks of the caves that the content alone defines (`caves.ron`).
struct CaveBlocks {
    stone: Spire,
    limestone: Spire,
    gloomrock: Spire,
    basalt: Spire,
    violet: Crystal,
    azure: Crystal,
    rose: Crystal,
    calcite: BlockId,
    lumecap: BlockId,
    lumecap_cap: BlockId,
    lumecap_stem: BlockId,
    glow_sprouts: BlockId,
    blossom_bush: BlockId,
    lantern_vine: BlockId,
    cave_blossom: BlockId,
    root_fringe: BlockId,
    glow_thread: BlockId,
}

impl CaveBlocks {
    fn of_the_content() -> Self {
        let named = |name: &str| BlockId::from_name(name).unwrap_or(BlockId::Stone);
        let spire = |rock: BlockId, name: &str| Spire {
            rock,
            base: named(&format!("{name}_spire_base")),
            body: named(&format!("{name}_spire")),
            tip: named(&format!("{name}_spire_tip")),
        };
        Self {
            stone: spire(BlockId::Stone, "stone"),
            limestone: spire(BlockId::Limestone, "limestone"),
            gloomrock: spire(BlockId::Gloomrock, "gloomrock"),
            basalt: spire(BlockId::Basalt, "basalt"),
            violet: Crystal {
                block: BlockId::Glowcrystal,
                cluster: BlockId::CrystalCluster,
                hanging: named("hanging_crystal_cluster"),
            },
            azure: Crystal {
                block: named("azure_crystal"),
                cluster: named("azure_cluster"),
                hanging: named("hanging_azure_cluster"),
            },
            rose: Crystal {
                block: named("rose_crystal"),
                cluster: named("rose_cluster"),
                hanging: named("hanging_rose_cluster"),
            },
            calcite: named("calcite"),
            lumecap: named("lumecap"),
            lumecap_cap: named("lumecap_cap"),
            lumecap_stem: named("lumecap_stem"),
            glow_sprouts: named("glow_sprouts"),
            blossom_bush: named("blossom_bush"),
            lantern_vine: named("lantern_vine"),
            cave_blossom: named("cave_blossom"),
            root_fringe: named("root_fringe"),
            glow_thread: named("glow_thread"),
        }
    }
}

/// The noises of the biomes of the caves of a world, and what they are dressed with.
pub struct Caverns {
    wet: Field,
    heat: Field,
    patch: Field,
    vein: Field,
    pools: Field,
    blocks: CaveBlocks,
    masks: Masks,
    /// The sheets of a round world.
    land: Option<Sheets>,
}

const SIDES: [IVec3; 4] = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z];

fn cell_random(seed: u32, pos: IVec3) -> PositionRandom<3> {
    PositionRandom {
        seed,
        coords: pos.to_array(),
    }
}

fn block(id: BlockId) -> BlockData {
    BlockData::new(id, BlockDirection::Front)
}

/// `id` turned one way or another by `random`: no two clusters of crystal look alike.
fn turned(id: BlockId, random: &PositionRandom<3>) -> BlockData {
    let direction = [
        BlockDirection::Front,
        BlockDirection::Right,
        BlockDirection::Back,
        BlockDirection::Left,
    ][random.below(SALT_TURN, 4) as usize];
    BlockData::new(id, direction)
}

impl Caverns {
    pub fn new(seed: u32, land: Option<&Sheets>) -> Self {
        let field = |salt, wavelength, wavelength_y| {
            Field::new(Noise3::new(seed, salt, (wavelength, wavelength_y), land))
        };
        let even = |salt, wavelength: f64| field(salt, wavelength, wavelength * 0.8);
        Self {
            wet: field(SALT_WET, WET_WAVELENGTH, WAVELENGTH_Y),
            heat: field(SALT_HEAT, HEAT_WAVELENGTH, WAVELENGTH_Y),
            patch: even(SALT_PATCH, PATCH_WAVELENGTH),
            vein: even(SALT_VEIN, VEIN_WAVELENGTH),
            pools: even(SALT_POOL, POOL_WAVELENGTH),
            blocks: CaveBlocks::of_the_content(),
            masks: Masks::default(),
            land: land.copied(),
        }
    }

    /// The biome of the cell `pos` of a deep world, if it lies in one.
    pub fn biome_at(&self, pos: IVec3) -> Option<CaveBiome> {
        if (BIOMES_TOP + 1..=UPPER_TOP).contains(&pos.y) {
            let wet = self.wet.get(pos);
            return if wet > GLOWWORM_FROM {
                Some(CaveBiome::Glowworm)
            } else if wet < LIMESTONE_BELOW {
                Some(CaveBiome::Limestone)
            } else {
                None
            };
        }
        if !(BIOMES_BOTTOM..=BIOMES_TOP).contains(&pos.y) {
            return None;
        }
        if pos.y < BASALT_BELOW && self.heat.get(pos) > BASALT_FROM {
            return Some(CaveBiome::Basalt);
        }
        let wet = self.wet.get(pos);
        if wet > LUSH_FROM {
            Some(CaveBiome::Lush)
        } else if wet < CRYSTAL_BELOW {
            Some(CaveBiome::Crystal)
        } else {
            None
        }
    }

    /// The biome the skin of the rock at `pos` is of: that of a cell a few blocks away, by the
    /// noise of the patches, so that two biomes run into each other in tongues rather than meeting
    /// along a line.
    fn skin_biome(&self, pos: IVec3) -> Option<CaveBiome> {
        let stray = |noise: &Field| (noise.get(pos) * 7.0).round() as i32;
        self.biome_at(pos + IVec3::new(stray(&self.patch), 0, stray(&self.vein)))
    }

    /// The colour of the crystals around `pos`.
    fn crystal(&self, pos: IVec3) -> &Crystal {
        let heat = self.heat.get(pos);
        if heat < AZURE_BELOW {
            &self.blocks.azure
        } else if heat > ROSE_FROM {
            &self.blocks.rose
        } else {
            &self.blocks.violet
        }
    }

    /// The spires of plain rock at `pos`.
    fn plain_spire(&self, pos: IVec3) -> &Spire {
        if pos.y < 0 {
            &self.blocks.gloomrock
        } else {
            &self.blocks.stone
        }
    }

    /// Whether the chunk at `chunk_pos` may hold cells the caverns change.
    fn reaches(chunk_pos: IVec3, underground: Underground) -> bool {
        let bottom = chunk_pos.y * CHUNK_SIZE;
        underground == Underground::Deep
            && bottom <= UPPER_TOP
            && bottom + CHUNK_SIZE > underground.lava_level()
    }

    /// Changes the rock around the caves of the chunk at `chunk_pos`, carved as `mask`, and the
    /// air in them, by the biome of each cell. `ceiling` gives the columns of the chunks around,
    /// asked only where the caves are near the surface.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn decorate(
        &self,
        seed: u32,
        caves: &Caves,
        underground: Underground,
        chunk_pos: IVec3,
        mask: CaveMask,
        ceiling: &CeilingOf,
        chunk: &mut Chunk,
    ) {
        if !Self::reaches(chunk_pos, underground) {
            return;
        }
        shared::perf_scope!("server.worldgen.caverns");
        let mut region = Region::new(caves, underground, &self.masks, ceiling, chunk_pos, mask);
        if region.is_solid() {
            return;
        }
        let origin = chunk_pos * CHUNK_SIZE;
        for y in 0..CHUNK_SIZE {
            if origin.y + y > UPPER_TOP {
                break;
            }
            for z in 0..CHUNK_SIZE {
                for x in 0..CHUNK_SIZE {
                    let local = IVec3::new(x, y, z);
                    let pos = origin + local;
                    if region.carved(pos) {
                        let grown = if pos.y > underground.lava_level() {
                            if chunk.get(local).is_some() {
                                continue;
                            }
                            self.in_the_air(&mut region, seed, pos)
                        } else if pos.y == underground.lava_level() {
                            self.on_the_lava(&mut region, seed, pos)
                        } else {
                            None
                        };
                        if let Some(grown) = grown {
                            chunk.set(local, grown);
                        }
                        continue;
                    }
                    let is_rock = chunk
                        .get(local)
                        .is_some_and(|b| matches!(b.id, BlockId::Gloomrock | BlockId::Stone));
                    if !is_rock || !region.is_deep_enough(pos) {
                        continue;
                    }
                    if let Some(skin) = self.skin(&mut region, seed, pos) {
                        chunk.set(local, block(skin));
                    }
                }
            }
        }
        self.form(&mut region, seed, chunk_pos, chunk);
    }

    /// Whether the rock at `pos` gives way to a pool: the floor there is level, with rock all
    /// round and under it, so that what fills it never runs out.
    fn is_pool(&self, region: &mut Region, pos: IVec3) -> bool {
        if !region.carved(pos + IVec3::Y) || region.carved(pos) || region.carved(pos - IVec3::Y) {
            return false;
        }
        let from = match self.biome_at(pos) {
            Some(CaveBiome::Lush) => 0.02,
            Some(CaveBiome::Limestone | CaveBiome::Glowworm) => -0.05,
            Some(CaveBiome::Basalt) => 0.2,
            _ => return false,
        };
        if pos.y <= region.lava_level() + 1
            || !region.is_deep_enough(pos)
            || self.pools.get(pos.with_y(0)) < from
        {
            return false;
        }
        (-1..=1).all(|dx| {
            (-1..=1).all(|dz| {
                let beside = pos + IVec3::new(dx, 0, dz);
                !region.carved(beside) && region.is_deep_enough(beside)
            })
        })
    }

    /// What the rock at `pos` turns into, if it is the skin of a cave.
    fn skin(&self, region: &mut Region, seed: u32, pos: IVec3) -> Option<BlockId> {
        let above = region.air(pos + IVec3::Y);
        let below = region.air(pos - IVec3::Y);
        let beside = SIDES.into_iter().any(|step| region.air(pos + step));
        if !above && !below && !beside {
            // the bed of a pool
            return (region.carved(pos + IVec3::Y * 2) && self.is_pool(region, pos + IVec3::Y))
                .then(|| match self.biome_at(pos) {
                    Some(CaveBiome::Basalt) => BlockId::Magma,
                    Some(CaveBiome::Lush) => BlockId::Clay,
                    Some(CaveBiome::Limestone) => self.blocks.calcite,
                    _ => BlockId::Gravel,
                });
        }
        let random = cell_random(seed, pos);
        let roll = random.unit(SALT_CELL);
        let over_the_lava = pos.y - region.lava_level();
        let patch = self.patch.get(pos) + (f64::from(roll) - 0.5) * 0.06;
        if over_the_lava <= 3 {
            // the shores of the lakes, baked by the lava
            let vein = self.vein.get(pos).abs();
            let hot = vein < 0.16 - 0.035 * f64::from(over_the_lava);
            return Some(if hot { BlockId::Magma } else { BlockId::Basalt });
        }
        if above && self.is_pool(region, pos) {
            return Some(match self.biome_at(pos) {
                Some(CaveBiome::Basalt) => BlockId::Lava,
                _ => BlockId::Water,
            });
        }
        match self.skin_biome(pos) {
            Some(CaveBiome::Lush) => {
                // the moss covers the floors, hangs over their edges and spots the rest
                let from = if above {
                    -0.5
                } else if below {
                    -0.1
                } else if region.air(pos + IVec3::Y * 2) {
                    -0.05
                } else {
                    0.22
                };
                if patch > from {
                    Some(BlockId::Moss)
                } else {
                    (above && patch < -0.55).then_some(BlockId::Clay)
                }
            }
            Some(CaveBiome::Crystal) => {
                let vein = self.vein.get(pos).abs();
                Some(if vein < 0.055 {
                    self.crystal(pos).block
                } else if vein < 0.17 || patch > 0.42 {
                    self.blocks.calcite
                } else {
                    BlockId::Geodestone
                })
            }
            Some(CaveBiome::Basalt) => {
                let vein = self.vein.get(pos).abs();
                // the veins widen toward the floor
                let width = if above { 0.06 } else { 0.028 };
                Some(if vein < width {
                    BlockId::Magma
                } else if patch < -0.4 {
                    BlockId::CobbledGloomrock
                } else {
                    BlockId::Basalt
                })
            }
            Some(CaveBiome::Limestone) => {
                // layers laid down one over the other, gently folded
                let fold = 5.0 * self.pools.get(pos) + f64::from(pos.y);
                Some(match fold.rem_euclid(9.0) as i32 {
                    0 | 1 => self.blocks.calcite,
                    _ => BlockId::Limestone,
                })
            }
            Some(CaveBiome::Glowworm) => {
                if below || patch > 0.0 {
                    Some(BlockId::Slate)
                } else if above && patch < -0.35 {
                    Some(BlockId::Gravel)
                } else {
                    None
                }
            }
            None if pos.y < 0 => {
                if patch > 0.45 {
                    Some(BlockId::CobbledGloomrock)
                } else if patch < -0.5 {
                    Some(BlockId::Slate)
                } else {
                    None
                }
            }
            None => {
                if above && patch > 0.42 {
                    Some(if pos.y > 26 {
                        BlockId::Moss
                    } else {
                        BlockId::Gravel
                    })
                } else if patch > 0.48 {
                    Some(BlockId::Cobblestone)
                } else if patch < -0.48 {
                    Some(BlockId::Slate)
                } else {
                    None
                }
            }
        }
    }

    /// The crust that floats on the lakes of lava: plates of basalt, their edges still glowing,
    /// over a source all the same once broken.
    fn on_the_lava(&self, region: &mut Region, seed: u32, pos: IVec3) -> Option<BlockData> {
        if !region.air(pos + IVec3::Y) {
            return None;
        }
        let crust = self.pools.get(pos) + 0.35 * self.patch.get(pos);
        let roll = cell_random(seed, pos).unit(SALT_CELL);
        if crust > 0.52 {
            Some(block(BlockId::Basalt))
        } else if crust > 0.44 && roll < 0.8 {
            Some(block(BlockId::Magma))
        } else {
            None
        }
    }

    /// What the air of a cave at `pos` holds, if anything, of what keeps to a single column:
    /// what hangs from its roof and what stands on its floor.
    fn in_the_air(&self, region: &mut Region, seed: u32, pos: IVec3) -> Option<BlockData> {
        // a roof within reach, then a floor
        let roof = (1..=MAX_HANG).find(|&d| !region.carved(pos + IVec3::Y * d));
        let floor = (1..=MAX_STAND).find(|&d| !region.carved(pos - IVec3::Y * d));
        if roof.is_none() && floor.is_none() {
            return None;
        }
        if !region.is_deep_enough(pos) {
            return None;
        }
        if let Some(up) = roof {
            let held = pos + IVec3::Y * up;
            // it stops a cell over the floor, or over the lava
            if region.air(pos - IVec3::Y) && region.is_deep_enough(held) {
                if let Some(hung) = self.hung(seed, held, up) {
                    return Some(hung);
                }
            }
        }
        let down = floor?;
        let ground = pos - IVec3::Y * down;
        // nothing stands in the lava, where the floor is another chunk's word for rock
        if ground.y <= region.lava_level() || self.is_pool(region, ground) {
            return None;
        }
        self.stood(region, seed, ground, down)
    }

    /// What hangs `down` cells under the rock `roof`, if anything.
    fn hung(&self, seed: u32, roof: IVec3, down: i32) -> Option<BlockData> {
        let random = cell_random(seed, roof);
        let roll = random.unit(SALT_HANG);
        let length = |most: u64| 1 + random.below(SALT_HANG + 1, most);
        // the patches where the roof is bare, and those where it is covered
        let dense = self.patch.get(roof) * 0.5 + 0.5;
        let spiked = |spire: &Spire, share: f64| {
            (f64::from(roll) < share * dense)
                .then(|| spire_piece(spire, down, length(3)))
                .flatten()
        };
        let b = &self.blocks;
        match self.biome_at(roof) {
            Some(CaveBiome::Lush) => {
                let share = f64::from(roll) / dense.max(0.05);
                if share < 0.42 {
                    let length = length(MAX_HANG as u64);
                    (down <= length).then(|| {
                        // a lantern at the end of one vine in three, and now and then above
                        let lit = random.below(SALT_HANG + 2, 3) == 0
                            && (down == length || (down + roof.x) % 3 == 0);
                        block(if lit {
                            b.lantern_vine
                        } else {
                            BlockId::CaveVine
                        })
                    })
                } else if share < 0.46 {
                    (down == 1).then(|| block(b.cave_blossom))
                } else if share < 0.6 {
                    (down == 1).then(|| block(b.root_fringe))
                } else {
                    None
                }
            }
            Some(CaveBiome::Crystal) => {
                (down == 1 && roll < 0.09).then(|| turned(self.crystal(roof).hanging, &random))
            }
            Some(CaveBiome::Basalt) => spiked(&b.basalt, 0.3),
            Some(CaveBiome::Limestone) => spiked(&b.limestone, 0.5),
            Some(CaveBiome::Glowworm) => (f64::from(roll) < 0.62 * dense * dense
                && down <= length(5))
            .then(|| block(b.glow_thread)),
            None if roof.y > 28 && dense > 0.6 => {
                (down == 1 && roll < 0.3).then(|| block(b.root_fringe))
            }
            None => spiked(self.plain_spire(roof), 0.24),
        }
    }

    /// What stands `up` cells over the rock `ground`, if anything.
    fn stood(&self, region: &mut Region, seed: u32, ground: IVec3, up: i32) -> Option<BlockData> {
        let random = cell_random(seed, ground);
        let roll = random.unit(SALT_STAND);
        let dense = self.patch.get(ground + IVec3::Y * 40) * 0.5 + 0.5;
        let spiked = |region: &mut Region, spire: &Spire, share: f64| {
            let length = 1 + random.below(SALT_STAND + 1, 2);
            // room over its tip
            let clear = (1..=length + 1).all(|d| region.air(ground + IVec3::Y * d));
            (clear && f64::from(roll) < share * dense)
                .then(|| spire_piece(spire, up, length))
                .flatten()
        };
        let b = &self.blocks;
        match self.biome_at(ground) {
            Some(CaveBiome::Lush) if up == 1 => {
                let share = f64::from(roll) / dense.max(0.05);
                if share < 0.2 {
                    Some(block(b.glow_sprouts))
                } else if share < 0.42 {
                    Some(block(BlockId::Fern))
                } else if share < 0.46 {
                    Some(block(b.lumecap))
                } else {
                    None
                }
            }
            Some(CaveBiome::Crystal) if up == 1 => (f64::from(roll) < 0.16 * dense)
                .then(|| turned(self.crystal(ground).cluster, &random)),
            Some(CaveBiome::Basalt) => spiked(region, &b.basalt, 0.05),
            // crystals here and there, whose light shows the hall
            Some(CaveBiome::Limestone) if up == 1 && random.below(SALT_STAND + 2, 70) == 0 => {
                Some(turned(b.azure.cluster, &random))
            }
            Some(CaveBiome::Limestone) => spiked(region, &b.limestone, 0.16),
            None => spiked(region, self.plain_spire(ground), 0.09),
            _ => None,
        }
    }

    /// The creatures born with the chunk at `chunk_pos`: a Mossback or two on the floor of the
    /// damp caves, a Shardling in the crystal caverns, now and then.
    pub fn chunk_creatures(
        &self,
        seed: u32,
        caves: &Caves,
        underground: Underground,
        chunk_pos: IVec3,
    ) -> Vec<ServerMob> {
        let origin = chunk_pos * CHUNK_SIZE;
        // the caves over height 0 have no creature of their own
        if !Self::reaches(chunk_pos, underground) || origin.y > BIOMES_TOP {
            return Vec::new();
        }
        let random = PositionRandom {
            seed,
            coords: chunk_pos.to_array(),
        };
        // these chunks lie under every surface
        let ceiling: &CeilingOf = &|_| unreachable!("no surface so deep");
        let own = caves.carve(origin);
        let mut region = Region::new(caves, underground, &self.masks, ceiling, chunk_pos, own);
        let mut creatures = Vec::new();
        for attempt in 0..3u64 {
            let salt = SALT_CREATURE + 8 * attempt;
            let (x, z) = (
                random.below(salt, CHUNK_SIZE as u64),
                random.below(salt + 1, CHUNK_SIZE as u64),
            );
            // The highest floor of the column in the chunk with room for two cells
            let floor = (1..CHUNK_SIZE - 2)
                .rev()
                .map(|y| origin + IVec3::new(x, y, z))
                .find(|&feet| {
                    let ground = feet - IVec3::Y;
                    region.air(feet)
                        && region.air(feet + IVec3::Y)
                        && !region.carved(ground)
                        && !self.is_pool(&mut region, ground)
                });
            let Some(feet) = floor else {
                continue;
            };
            let kind = match self.biome_at(feet) {
                Some(CaveBiome::Lush) if random.unit(salt + 2) < 0.45 => MobKind::Mossback,
                Some(CaveBiome::Crystal) if random.unit(salt + 2) < 0.35 => MobKind::Shardling,
                _ => continue,
            };
            let position = ServerMob::standing_at(
                kind,
                feet.x as f32 + 0.5,
                feet.y as f32,
                feet.z as f32 + 0.5,
            );
            creatures.push(
                ServerMob {
                    rotation: Quat::from_rotation_y(random.unit(salt + 3) * TAU),
                    action_ticks: 1 + random.below(salt + 4, 200) as u32,
                    ..ServerMob::new(kind, position)
                }
                .in_tier(underground.tier_at(feet.y)),
            );
        }
        creatures
    }

    /// The cells of the biome `biome` around `from`, the nearest first, looked for every 16 blocks
    /// within `radius` along each axis, at a few heights. `place` gives the one place of a column
    /// seen from `from`, which may be past an edge of a round world.
    pub fn nearest<'a>(
        &'a self,
        biome: CaveBiome,
        from: IVec2,
        radius: i32,
        place: impl Fn(IVec2) -> IVec2 + 'a,
    ) -> impl Iterator<Item = IVec3> + 'a {
        const STEP: i32 = 16;
        let heights = biome.heights();
        (0..=radius / STEP).flat_map(move |ring| {
            let mut found: Vec<(i64, IVec3)> = Vec::new();
            for dx in -ring..=ring {
                for dz in -ring..=ring {
                    if dx.abs() != ring && dz.abs() != ring {
                        continue;
                    }
                    let column = from + IVec2::new(dx, dz) * STEP;
                    let there = place(column);
                    for y in heights {
                        let pos = IVec3::new(there.x, y, there.y);
                        if self.biome_at(pos) == Some(biome) {
                            let distance = (column - from).as_i64vec2().length_squared();
                            found.push((distance, pos));
                        }
                    }
                }
            }
            found.sort_by_key(|&(distance, _)| distance);
            found.into_iter().map(|(_, pos)| pos)
        })
    }
}

/// The piece of a spire `length` long of the rock `spire` in the cell `at` from its root, from 1.
fn spire_piece(spire: &Spire, at: i32, length: i32) -> Option<BlockData> {
    match length - at {
        0 => Some(block(spire.tip)),
        1 => Some(block(spire.body)),
        d if d > 1 => Some(block(spire.base)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[test]
    fn the_biomes_of_the_caves_depend_only_on_the_seed_and_keep_to_their_heights() {
        let caverns = Caverns::new(11, None);
        let again = Caverns::new(11, None);
        let other = Caverns::new(12, None);
        let mut found = HashMap::new();
        let mut differs = false;
        for x in (-2000..2000).step_by(37) {
            for z in (-2000..2000).step_by(41) {
                for y in [UPPER_TOP + 1, 30, 10, -1, -20, -40, -60] {
                    let pos = IVec3::new(x, y, z);
                    let biome = caverns.biome_at(pos);
                    assert_eq!(biome, again.biome_at(pos));
                    differs |= biome != other.biome_at(pos);
                    if !(BIOMES_BOTTOM..=UPPER_TOP).contains(&y) {
                        assert_eq!(biome, None);
                    }
                    if let Some(biome) = biome {
                        // each has its height: where it is looked for, its side of height 0
                        assert!(biome.heights().iter().all(|&at| (at > 0) == (y >= 0)));
                        *found.entry(biome).or_insert(0) += 1;
                    }
                }
            }
        }
        assert!(differs);
        for biome in CaveBiome::ALL {
            assert!(
                found.get(&biome).copied().unwrap_or(0) > 20,
                "{biome:?}: {found:?}"
            );
            assert_eq!(CaveBiome::from_name(biome.name()), Some(biome));
        }
    }

    /// Every cell of the chunks `range` along x and z of the layers `layers`.
    fn cells(
        generator: &super::super::WorldGenerator,
        range: std::ops::Range<i32>,
        layers: std::ops::Range<i32>,
    ) -> HashMap<IVec3, Option<BlockData>> {
        let mut cells = HashMap::new();
        for x in range.clone() {
            for z in range.clone() {
                for y in layers.clone() {
                    let chunk_pos = IVec3::new(x, y, z);
                    let chunk = generator.generate_chunk(chunk_pos);
                    for i in 0..CHUNK_SIZE.pow(3) {
                        let local = IVec3::new(i % 16, i / 16 % 16, i / 256);
                        cells.insert(chunk_pos * CHUNK_SIZE + local, chunk.get(local).copied());
                    }
                }
            }
        }
        cells
    }

    #[test]
    fn a_chunk_of_the_caves_is_the_same_whichever_chunk_came_first() {
        use super::super::WorldGenerator;
        let first = WorldGenerator::flat(5);
        let second = WorldGenerator::flat(5);
        for layer in [-3, -2, 0, 1] {
            for x in (-3..3).rev() {
                second.generate_chunk(IVec3::new(x, layer, 1));
            }
            for x in -3..3 {
                let pos = IVec3::new(x, layer, 1);
                let (a, b) = (first.generate_chunk(pos), second.generate_chunk(pos));
                for i in 0..CHUNK_SIZE.pow(3) {
                    let local = IVec3::new(i % 16, i / 16 % 16, i / 256);
                    assert_eq!(a.get(local), b.get(local), "{pos} {local}");
                }
                let creatures = |g: &WorldGenerator| -> Vec<Vec3> {
                    g.chunk_animals(pos)
                        .iter()
                        .map(|mob| mob.position)
                        .collect()
                };
                assert_eq!(creatures(&first), creatures(&second));
            }
        }
    }

    #[test]
    fn what_grows_in_the_caves_is_held_and_their_pools_never_run_out() {
        use super::super::WorldGenerator;
        let mut dressed = 0;
        for seed in [3, 14] {
            let generator = WorldGenerator::flat(seed);
            let cells = cells(&generator, -4..4, -4..3);
            for (&pos, &cell) in &cells {
                let Some(block) = cell.filter(|_| pos.y <= UPPER_TOP) else {
                    continue;
                };
                let at = |step: IVec3| cells.get(&(pos + step)).copied();
                let liquid = matches!(block.id, BlockId::Water | BlockId::Lava);
                let air = |step: IVec3| at(step) == Some(None);
                if block.id.hangs() {
                    dressed += 1;
                    assert!(
                        !air(IVec3::Y),
                        "seed {seed}: {block:?} at {pos} hangs from nothing"
                    );
                } else if block.id.get_hitbox() == shared::world::BlockHitbox::None && !liquid {
                    dressed += 1;
                    assert!(
                        !air(IVec3::NEG_Y),
                        "seed {seed}: {block:?} at {pos} stands on nothing"
                    );
                }
                if pos.y < 0 && liquid && block.level == 0 {
                    for step in SIDES.into_iter().chain([IVec3::NEG_Y]) {
                        assert!(!air(step), "seed {seed}: {block:?} at {pos} runs out");
                    }
                }
            }
        }
        assert!(dressed > 0);
    }
}
