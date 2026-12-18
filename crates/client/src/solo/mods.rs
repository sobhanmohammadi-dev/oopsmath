//! Compatibility layer for the removed mod runtime.
//!
//! The single-player game has no mods: these types keep the signatures used by the solo
//! simulation and return empty results.

use std::path::Path;
use std::sync::Arc;

use bevy::math::{IVec3, Vec3};
use bevy::prelude::*;
use bevy_renet::renet::ClientId;
use shared::commands::ModNames;
use shared::messages::SceneryChange;
use shared::world::{
    BlockId, Chunk, ChunkMap, DeclaredBody, MobKind, SkyWell, Solar, Vault, WorldGenSettings,
};

use crate::solo::world::data::ServerWorldMap;
use crate::solo::world::generation::WorldGenerator;
use shared::world::TerrainNoises;

pub const SOUND_RADIUS: f32 = 16.0;
pub const WORLD_EXTENT: i32 = 30_000_000;
pub const STATES_DIR: &str = "mods";

#[derive(Resource, Default)]
pub struct Mods;

#[derive(Default, Clone, Debug)]
pub struct ModLimits;

pub fn floor_of(worldgen: &WorldgenMods, bottom: i32) -> i32 {
    let _ = worldgen;
    bottom
}

pub fn reserved_of<T>(_generator: &T) -> () {}

#[derive(Default)]
pub struct WorldgenMods;

impl WorldgenMods {
    pub fn apply(&self, _chunk_pos: IVec3, _chunk: &mut Chunk) {}

    pub fn surface_at(&self, _x: i32, _z: i32) -> Option<i32> {
        None
    }

    pub fn prepare_thread(&self) {}
}

#[derive(Clone, Debug)]
pub enum HallSlot {
    Record(String),
    Crown(u32),
}

#[derive(Clone, Debug)]
pub struct HallPlinth {
    pub at: Vec3,
    pub yaw: f32,
    pub slot: HallSlot,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ModEvent {
    Joined(PlayerId),
    Left(PlayerId),
    Respawned(PlayerId),
    BlockBroken {
        player: PlayerId,
        pos: IVec3,
        block: BlockId,
    },
    BlockPlaced {
        player: PlayerId,
        pos: IVec3,
        block: BlockId,
    },
    Died {
        player: PlayerId,
        killer: Option<PlayerId>,
    },
}

use shared::messages::PlayerId;

#[derive(Default)]
pub struct ModEvents {
    pub queue: Vec<ModEvent>,
    pub mobs: Vec<MobKind>,
    pub items: Vec<shared::world::ItemId>,
    pub players: bool,
}

impl ModEvents {
    pub fn push(&mut self, event: ModEvent) {
        self.queue.push(event);
    }
}

impl Mods {
    pub fn start(_packs: Option<&Path>, _limits: ModLimits) -> Self {
        Self
    }

    pub fn start_with(
        _packs: Option<&Path>,
        _limits: ModLimits,
        _seed: u32,
        _settings: &WorldGenSettings,
    ) -> Self {
        Self
    }

    pub fn set_now(&mut self, _tick: u64) {}

    pub fn load_states(&mut self, _dir: &Path, _map: &mut ServerWorldMap) {}

    pub fn save_states(&mut self, _map: &mut ServerWorldMap) -> Vec<(String, Vec<u8>)> {
        Vec::new()
    }

    pub fn mark_events(&mut self, _events: &mut ModEvents) {}

    pub fn ticks_block(&self, _id: BlockId) -> bool {
        false
    }

    pub fn is_spectating(&self, _id: PlayerId) -> bool {
        false
    }

    pub fn names(&self) -> ModNames {
        ModNames::default()
    }

    pub fn sky_wells(&self) -> Vec<SkyWell> {
        Vec::new()
    }

    pub fn vault(&self) -> Option<Vault> {
        None
    }

    pub fn declared_bodies(&self) -> Vec<DeclaredBody> {
        Vec::new()
    }

    pub fn solar(&self) -> Option<Solar> {
        None
    }

    pub fn scenery(&self) -> Vec<SceneryChange> {
        Vec::new()
    }

    pub fn command_names(&self) -> Vec<String> {
        Vec::new()
    }

    pub fn is_open_command(&self, _name: &str) -> bool {
        false
    }

    pub fn enabled_packs(&self) -> Option<&'static [String]> {
        None
    }

    pub fn loaded_packs(&self) -> Vec<(&'static str, bool)> {
        Vec::new()
    }

    pub fn heard(&mut self, _id: ClientId, _message: &str) {}

    pub fn locate(
        &mut self,
        _place: &str,
        _from: IVec3,
        _map: &mut ServerWorldMap,
    ) -> Result<Option<IVec3>, String> {
        Err("Unknown command".to_string())
    }

    pub fn run_command(
        &mut self,
        _line: &str,
        _client: ClientId,
        _map: &mut ServerWorldMap,
    ) -> Result<String, String> {
        Err("Unknown command".to_string())
    }

    pub fn worldgen<U>(
        &mut self,
        _terrain: Arc<TerrainNoises>,
        _seed: u32,
        _bottom: i32,
        _reserved: U,
    ) -> Option<Arc<WorldgenMods>> {
        None
    }

    pub fn lowest_floor(&self, floor: i32, _bottom: i32) -> i32 {
        floor
    }

    pub fn set_terrain(&mut self, _seed: u32, _generator: Option<&Arc<WorldGenerator>>) {}

    pub fn set_worldgen_on(&mut self, _chunks: &mut ChunkMap) {}

    pub fn take_notices(&mut self) -> Vec<String> {
        Vec::new()
    }
}

pub fn reload_mods_system() {}
pub fn use_system() {}
pub fn tick_system() {}
pub fn events_system() {}
pub fn network_system() {}
pub fn lay_maps_system() {}
pub fn flush_system() {}
pub fn think_system() {}

pub mod maps {
    pub fn clear() {}
}
