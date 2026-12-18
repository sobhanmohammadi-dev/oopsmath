//! The air aboard the stations and the ships (`docs/rfcs/ship-modules.md`, Stations): the sealed
//! rooms of their grids, around their habitats and their air regenerators, which turn the power
//! of their networks into air (`shared::world::power::regen`) as those of the world do
//! (`world::rooms`). A grid is open all around, and its rooms are found again when it changes
//! and once a second, for its doors and its curtains of air.

use std::collections::{HashMap, HashSet};

use bevy::math::{IVec3, Vec3};
use bevy::prelude::{Res, ResMut, Resource};
use shared::vehicles::{modules, Vehicle, VehicleId};
use shared::world::power::regen::{self, RegenRoom};
use shared::world::power::PowerKind;
use shared::world::rooms::{fill, generator_cell};
use shared::world::{BlockId, ChunkMap};

use crate::solo::init::ServerTime;
use crate::solo::world::data::ServerWorldMap;

/// How many world ticks apart the rooms aboard are found again.
const LOOK_EVERY: u64 = shared::WORLD_TICKS_PER_SECOND;
/// How full of air a room aboard is when its crew breathes.
const BREATHED: f32 = 0.5;

/// A sealed room of a vehicle's grid, and the air in it, in cells' worth.
#[derive(Clone, Debug)]
struct Cabin {
    cells: HashSet<IVec3>,
    air: f32,
}

/// The rooms of a vehicle, and the cells its regenerators breathe into, in one of them each.
#[derive(Clone, Debug, Default)]
struct Cabins {
    revision: u64,
    rooms: Vec<Cabin>,
    vents: Vec<(IVec3, IVec3, Option<usize>)>,
}

/// The rooms aboard the vehicles of the world.
#[derive(Resource, Default)]
pub struct AirAboard(HashMap<VehicleId, Cabins>);

impl AirAboard {
    /// Whether the world point `at` is in a room aboard where one breathes.
    pub fn breathable_at(&self, chunks: &ChunkMap, at: Vec3) -> bool {
        self.0.iter().any(|(id, cabins)| {
            let Some(vehicle) = chunks.vehicles().get(*id) else {
                return false;
            };
            let cell = vehicle.pose.to_local(at).floor().as_ivec3();
            cabins.rooms.iter().any(|room| {
                room.cells.contains(&cell) && room.air >= BREATHED * room.cells.len() as f32
            })
        })
    }
}

/// The cell the regenerator at `at` of `vehicle` breathes into: the inside of a habitat, the
/// cell before the vent of a block.
fn vent_of(vehicle: &Vehicle, at: IVec3) -> Option<IVec3> {
    let block = vehicle.block(at)?;
    if block.id == BlockId::Habitat {
        let axes = modules::axes(block);
        return Some(at + (axes * Vec3::new(0.0, 1.0, 1.0)).round().as_ivec3());
    }
    generator_cell(&vehicle.grid, at)
}

/// Finds the rooms of `vehicle` again, those of `before` giving theirs their air.
fn look(vehicle: &Vehicle, before: &Cabins) -> Cabins {
    let mut found = Cabins {
        revision: vehicle.revision(),
        ..Cabins::default()
    };
    let regenerators = vehicle.blocks().filter(|(_, block)| {
        block.id.power() == Some(PowerKind::Regenerator) && !modules::is_faulty(block)
    });
    for (at, _) in regenerators {
        let Some(vent) = vent_of(vehicle, at) else {
            continue;
        };
        let known = found
            .rooms
            .iter()
            .position(|room| room.cells.contains(&vent));
        let room = known.or_else(|| {
            let part = fill(&vehicle.grid, vent);
            if !part.sealed || part.cells.is_empty() {
                return None;
            }
            let cells: HashSet<IVec3> = part.cells.into_iter().collect();
            let air: f32 = before
                .rooms
                .iter()
                .map(|old| {
                    let shared = old.cells.intersection(&cells).count();
                    old.air * shared as f32 / old.cells.len().max(1) as f32
                })
                .sum();
            // a vehicle just loaded: what its regenerators kept of its air
            let kept = if before.revision == 0 {
                let cell = vehicle.grid.power_cell(at).copied().unwrap_or_default();
                regen::kept_air(&cell, vent)
            } else {
                0.0
            };
            let air = air.max(kept).min(cells.len() as f32);
            found.rooms.push(Cabin { cells, air });
            Some(found.rooms.len() - 1)
        });
        found.vents.push((at, vent, room));
    }
    found
}

/// A world tick of the air aboard every vehicle, right after the power of their networks.
pub fn air_aboard_system(
    mut air: ResMut<AirAboard>,
    mut world_map: ResMut<ServerWorldMap>,
    time: Res<ServerTime>,
) {
    step(&mut air, &mut world_map.chunks, time.0);
}

/// A world tick of `air` over the vehicles of `chunks`, at `tick`.
pub fn step(air: &mut AirAboard, chunks: &mut ChunkMap, tick: u64) {
    air.0.retain(|id, _| chunks.vehicles().contains(*id));
    for (id, vehicle) in chunks.vehicles_mut().iter_mut() {
        let cabins = air.0.entry(id).or_default();
        let due = (tick + id.0).is_multiple_of(LOOK_EVERY);
        if cabins.revision != vehicle.revision() || due && !cabins.vents.is_empty() {
            *cabins = look(vehicle, cabins);
        }
        let Cabins { rooms, vents, .. } = cabins;
        for &(at, vent, room) in vents.iter() {
            let Some(before) = vehicle.grid.power_cell(at).copied() else {
                continue;
            };
            let mut cell = before;
            match room.and_then(|room| rooms.get_mut(room)) {
                Some(room) => {
                    let rate = vehicle
                        .block(at)
                        .map_or(0, |block| block.id.power_props().rate);
                    let cells = room.cells.len() as f32;
                    room.air = regen::breathe(&mut cell, rate, room.air, cells);
                    let found = if room.air >= cells - f32::EPSILON {
                        RegenRoom::Full
                    } else {
                        RegenRoom::Takes
                    };
                    found.mark(&mut cell);
                    regen::keep_air(&mut cell, vent, room.air);
                }
                None => {
                    RegenRoom::NotSealed.mark(&mut cell);
                    regen::keep_air(&mut cell, vent, 0.0);
                }
            }
            if cell != before {
                vehicle.grid.insert_power_cell(at, cell);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::vehicles::parts::facing_block;
    use shared::vehicles::VehiclePose;
    use shared::world::power::PowerCell;

    const ID: VehicleId = VehicleId(3);
    const OUT: IVec3 = IVec3::NEG_Z;

    /// A habitat shut by a dome, with `end` at its other end, its regenerator fed for `ticks`.
    fn station(end: Option<BlockId>, curtains: bool, ticks: u64) -> (ChunkMap, AirAboard) {
        let mut blocks = vec![
            (IVec3::ZERO, facing_block(BlockId::Habitat, OUT)),
            (OUT * 9, facing_block(BlockId::Dome, OUT)),
        ];
        if let Some(end) = end {
            blocks.push((-OUT, facing_block(end, -OUT)));
        }
        let mut vehicle = Vehicle::from_blocks(blocks, VehiclePose::at(Vec3::splat(100.0)));
        assert!(vehicle.take_refused().is_empty());
        if let Some(end) = end {
            let block = facing_block(end, -OUT);
            modules::set_curtains(&mut vehicle.grid, -OUT, &block, curtains);
        }
        vehicle
            .grid
            .insert_power_cell(IVec3::ZERO, PowerCell::default());
        let mut chunks = ChunkMap::default();
        chunks.vehicles_mut().insert(ID, vehicle);
        let mut air = AirAboard::default();
        for tick in 0..ticks {
            step(&mut air, &mut chunks, tick);
            let vehicle = chunks.vehicles_mut().get_mut(ID).unwrap();
            let rate = BlockId::Habitat.power_props().rate;
            let mut cell = *vehicle.grid.power_cell(IVec3::ZERO).unwrap();
            if regen::want(&cell, rate).is_ok() {
                cell.energy = rate;
                vehicle.grid.insert_power_cell(IVec3::ZERO, cell);
            }
        }
        (chunks, air)
    }

    /// The bugs caught: a station open to the Void that is breathed in, one shut that is not, a
    /// curtain that holds the air without power, and the air outside the hull breathed.
    #[test]
    fn a_station_is_breathed_in_only_once_it_is_shut_and_its_curtains_have_power() {
        let long = 2000;
        for (end, curtains, breathed) in [
            (None, false, false),
            (Some(BlockId::Dome), false, true),
            (Some(BlockId::Airlock), false, false),
            (Some(BlockId::Airlock), true, true),
            (Some(BlockId::DockingPort), true, true),
        ] {
            let (chunks, air) = station(end, curtains, long);
            let vehicle = chunks.vehicles().get(ID).unwrap();
            let inside = vehicle.pose.to_world(Vec3::new(0.5, 2.5, -3.5));
            let outside = vehicle.pose.to_world(Vec3::new(8.5, 2.5, -3.5));
            assert_eq!(
                air.breathable_at(&chunks, inside),
                breathed,
                "{end:?} {curtains}"
            );
            assert!(!air.breathable_at(&chunks, outside));
        }
    }
}
