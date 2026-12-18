//! The vehicles of a world on disk: `<world>/vehicles.bin`, every vehicle with its blocks (in
//! the numbers of the world, `SavedBlocks`), its pose, how it moves, its fuel, its ergol, the
//! state of its landing gear and parachutes, the states of its electrical devices (a battery's
//! charge, `docs/rfcs/electricity-aboard.md`, A2), its Earth (`Vehicle::sky_anchor`), what its
//! containers and its furnaces hold and what it is docked to. Written whole at each save of the world, before its metadata, which lists the numbers of the blocks. The file starts with
//! `VERSION`; those written before it (`StoredVehiclesV5`, `StoredVehiclesV4`, `StoredVehiclesV3`, `StoredVehiclesV2`, then
//! `SavedVehicles`) are still read, their devices empty before the third.

use std::collections::HashMap;
use std::path::Path;

use bevy::log::error;
use bevy::math::{IVec2, IVec3, Vec3};
use serde::{Deserialize, Serialize};
use shared::vehicles::links::Link;
use shared::vehicles::{cargo, Vehicle, VehicleId, VehiclePose};
use shared::world::power::PowerCell;
use shared::world::{Chunk, ChunkMap, Container, Furnace, Solar};

use crate::solo::world::block_numbers::SavedBlocks;

/// The file of the vehicles in the folder of a world.
pub const VEHICLES_FILE: &str = "vehicles.bin";

/// The first number of the file since the furnaces aboard: never a count of vehicles of the
/// first version, which starts with it, as there are far fewer
/// (`shared::vehicles::MAX_VEHICLES`).
const VERSION: u64 = 0x5645_4849_0006;
/// The first number of the file from the containers aboard to the furnaces aboard.
const VERSION_5: u64 = 0x5645_4849_0005;
/// The first number of the file from the solar system to the containers aboard.
const VERSION_4: u64 = 0x5645_4849_0004;
/// The first number of the file from the devices' cells to the solar system.
const VERSION_3: u64 = 0x5645_4849_0003;
/// The first number of the file from the ergol to the devices' cells.
const VERSION_2: u64 = 0x5645_4849_0002;

/// The file as written now.
#[derive(Serialize, Deserialize)]
struct StoredVehicles {
    version: u64,
    vehicles: Vec<StoredVehicle>,
    /// The Earth of each of `vehicles`, in their order.
    sky_anchors: Vec<IVec2>,
    /// What each of `vehicles` carries, in their order.
    loads: Vec<StoredLoad>,
    /// The furnaces of each of `vehicles`, in their order, by cell: those that were used.
    furnaces: Vec<Vec<(IVec3, Furnace)>>,
}

/// The file as written from the containers aboard to the furnaces aboard (`VERSION_5`).
#[derive(Serialize, Deserialize)]
struct StoredVehiclesV5 {
    version: u64,
    vehicles: Vec<StoredVehicle>,
    sky_anchors: Vec<IVec2>,
    loads: Vec<StoredLoad>,
}

/// What a vehicle carries, and what it is docked to.
#[derive(Serialize, Deserialize, Default)]
struct StoredLoad {
    /// What its containers hold, by cell: those that hold something.
    containers: Vec<(IVec3, Container)>,
    docked: Option<Link>,
}

/// The file as written from the solar system to the containers aboard (`VERSION_4`).
#[derive(Serialize, Deserialize)]
struct StoredVehiclesV4 {
    version: u64,
    vehicles: Vec<StoredVehicle>,
    sky_anchors: Vec<IVec2>,
}

/// The file as written from the devices' cells to the solar system (`VERSION_3`).
#[derive(Serialize, Deserialize)]
struct StoredVehiclesV3 {
    version: u64,
    vehicles: Vec<StoredVehicle>,
}

#[derive(Serialize, Deserialize)]
struct StoredVehicle {
    saved: SavedVehicle,
    ergol: f32,
    gear_held: bool,
    chute_open: bool,
    /// The states of its electrical devices, by cell.
    power_cells: Vec<(IVec3, PowerCell)>,
}

/// The file as written from the ergol to the devices' cells (`VERSION_2`).
#[derive(Serialize, Deserialize)]
struct StoredVehiclesV2 {
    version: u64,
    vehicles: Vec<StoredVehicleV2>,
}

#[derive(Serialize, Deserialize)]
struct StoredVehicleV2 {
    saved: SavedVehicle,
    ergol: f32,
    gear_held: bool,
    chute_open: bool,
}

/// The file as written before the ergol.
#[derive(Serialize, Deserialize)]
struct SavedVehicles {
    vehicles: Vec<SavedVehicle>,
}

#[derive(Serialize, Deserialize)]
struct SavedVehicle {
    id: VehicleId,
    #[serde(with = "shared::codec::wire_chunks")]
    chunks: HashMap<IVec3, Chunk>,
    pose: VehiclePose,
    velocity: Vec3,
    spin: Vec3,
    anchored: bool,
    fuel: f32,
}

/// Writes every vehicle of `chunks` into the folder of the world `dir`, their blocks in the
/// numbers of the world `blocks`, which the metadata written next lists. A world that never
/// had a vehicle writes nothing.
pub fn save_vehicles(dir: Option<&Path>, chunks: &ChunkMap, blocks: &SavedBlocks) {
    let Some(dir) = dir else {
        return;
    };
    let path = dir.join(VEHICLES_FILE);
    if chunks.vehicles().is_empty() && !path.exists() {
        return;
    }
    let saved = StoredVehicles {
        version: VERSION,
        vehicles: chunks
            .vehicles()
            .iter()
            .map(|(id, vehicle)| StoredVehicle {
                saved: SavedVehicle {
                    id,
                    chunks: vehicle
                        .chunks()
                        .into_iter()
                        .map(|(pos, chunk)| (pos, blocks.write(&chunk)))
                        .collect(),
                    pose: vehicle.pose,
                    velocity: vehicle.velocity,
                    spin: vehicle.spin,
                    anchored: vehicle.anchored,
                    fuel: vehicle.fuel,
                },
                ergol: vehicle.ergol(),
                gear_held: vehicle.gear_held,
                chute_open: vehicle.chute_open,
                power_cells: power_cells(vehicle),
            })
            .collect(),
        sky_anchors: chunks
            .vehicles()
            .iter()
            .map(|(_, vehicle)| vehicle.sky_anchor)
            .collect(),
        loads: chunks
            .vehicles()
            .iter()
            .map(|(_, vehicle)| StoredLoad {
                containers: cargo::contents(&vehicle.grid)
                    .into_iter()
                    .map(|(cell, contents)| (cell, contents.clone()))
                    .collect(),
                docked: vehicle.docked,
            })
            .collect(),
        furnaces: chunks
            .vehicles()
            .iter()
            .map(|(_, vehicle)| {
                cargo::furnaces(&vehicle.grid)
                    .into_iter()
                    .map(|(cell, furnace)| (cell, furnace.clone()))
                    .collect()
            })
            .collect(),
    };
    let part = dir.join(format!("{VEHICLES_FILE}.part"));
    let written = std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(&part, shared::encode_stored(&saved)))
        .and_then(|()| std::fs::rename(&part, &path));
    if let Err(err) = written {
        error!("Could not save the vehicles in {}: {err}", path.display());
    }
}

/// The states of the electrical devices of `vehicle`, by cell, in order.
fn power_cells(vehicle: &Vehicle) -> Vec<(IVec3, PowerCell)> {
    let mut cells: Vec<(IVec3, PowerCell)> = vehicle
        .grid
        .chunk_positions()
        .flat_map(|chunk_pos| vehicle.grid.power_cells_of_chunk(chunk_pos))
        .map(|(cell, state)| (cell, *state))
        .collect();
    cells.sort_by_key(|(cell, _)| cell.to_array());
    cells
}

/// A vehicle read: its Earth, what it carries, its furnaces.
type ReadVehicle = (StoredVehicle, IVec2, StoredLoad, Vec<(IVec3, Furnace)>);

/// The vehicles of a file of any version, each with its Earth (the land it is over, in a file
/// that does not tell it), with what it carries and with its furnaces.
fn read_stored(bytes: &[u8]) -> Option<Vec<ReadVehicle>> {
    if let Ok(stored) = shared::decode_stored::<StoredVehicles>(bytes) {
        if stored.version == VERSION {
            return Some(
                stored
                    .vehicles
                    .into_iter()
                    .zip(stored.sky_anchors)
                    .zip(stored.loads)
                    .zip(stored.furnaces)
                    .map(|(((vehicle, anchor), load), furnaces)| (vehicle, anchor, load, furnaces))
                    .collect(),
            );
        }
    }
    if let Ok(stored) = shared::decode_stored::<StoredVehiclesV5>(bytes) {
        if stored.version == VERSION_5 {
            return Some(
                stored
                    .vehicles
                    .into_iter()
                    .zip(stored.sky_anchors)
                    .zip(stored.loads)
                    .map(|((vehicle, anchor), load)| (vehicle, anchor, load, Vec::new()))
                    .collect(),
            );
        }
    }
    if let Ok(stored) = shared::decode_stored::<StoredVehiclesV4>(bytes) {
        if stored.version == VERSION_4 {
            return Some(
                stored
                    .vehicles
                    .into_iter()
                    .zip(stored.sky_anchors)
                    .map(|(vehicle, anchor)| (vehicle, anchor, StoredLoad::default(), Vec::new()))
                    .collect(),
            );
        }
    }
    let third = shared::decode_stored::<StoredVehiclesV3>(bytes)
        .ok()
        .filter(|stored| stored.version == VERSION_3);
    let second = || {
        let stored = shared::decode_stored::<StoredVehiclesV2>(bytes).ok()?;
        (stored.version == VERSION_2).then_some(stored.vehicles)
    };
    let vehicles: Vec<StoredVehicle> = if let Some(stored) = third {
        stored.vehicles
    } else if let Some(vehicles) = second() {
        vehicles
            .into_iter()
            .map(|stored| StoredVehicle {
                saved: stored.saved,
                ergol: stored.ergol,
                gear_held: stored.gear_held,
                chute_open: stored.chute_open,
                power_cells: Vec::new(),
            })
            .collect()
    } else {
        shared::decode_stored::<SavedVehicles>(bytes)
            .ok()?
            .vehicles
            .into_iter()
            .map(|saved| StoredVehicle {
                saved,
                ergol: 0.0,
                gear_held: false,
                chute_open: false,
                power_cells: Vec::new(),
            })
            .collect()
    };
    let with_earth = |vehicle: StoredVehicle| {
        let at = vehicle.saved.pose.translation;
        let anchor = Solar::anchor_of(at.x, at.z);
        (vehicle, anchor, StoredLoad::default(), Vec::new())
    };
    Some(vehicles.into_iter().map(with_earth).collect())
}

/// Reads the vehicles of the world in `dir` into `chunks`, their blocks saved in the numbers of
/// the world `blocks`.
pub fn load_vehicles(dir: &Path, chunks: &mut ChunkMap, blocks: &SavedBlocks) {
    let path = dir.join(VEHICLES_FILE);
    let Ok(bytes) = std::fs::read(&path) else {
        return;
    };
    let Some(stored) = read_stored(&bytes) else {
        error!("Could not read the vehicles of {}", path.display());
        return;
    };
    for (stored, sky_anchor, load, furnaces) in stored {
        let StoredVehicle {
            saved,
            ergol,
            gear_held,
            chute_open,
            power_cells,
        } = stored;
        let mut vehicle = Vehicle::from_chunks(
            saved
                .chunks
                .into_iter()
                .map(|(pos, chunk)| (pos, blocks.read(chunk))),
            saved.pose,
        );
        vehicle.velocity = saved.velocity;
        vehicle.spin = saved.spin;
        vehicle.anchored = saved.anchored;
        vehicle.fuel = saved.fuel;
        vehicle.set_ergol(ergol);
        vehicle.gear_held = gear_held;
        vehicle.chute_open = chute_open;
        vehicle.sky_anchor = sky_anchor;
        // a cell where its device no longer stands is not taken
        for (cell, state) in power_cells {
            vehicle.grid.insert_power_cell(cell, state);
        }
        for (cell, contents) in load.containers {
            if let Some(held) = cargo::contents_mut(&mut vehicle.grid, cell) {
                *held = contents;
            }
        }
        for (cell, furnace) in furnaces {
            vehicle.grid.insert_furnace(cell, furnace);
        }
        vehicle.weigh_cargo();
        vehicle.docked = load.docked;
        if !vehicle.is_empty() {
            chunks.vehicles_mut().insert(saved.id, vehicle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solo::world::block_numbers::SavedNumbers;
    use shared::vehicles::parts::facing_block;
    use shared::world::{BlockData, BlockDirection, BlockId, ItemId};

    #[test]
    fn a_vehicle_saved_is_loaded_back_with_its_blocks_pose_anchor_fuel_and_ergol() {
        let tmp = tempfile::tempdir().unwrap();
        let blocks = vec![
            (
                IVec3::ZERO,
                BlockData::new(BlockId::VehicleCore, BlockDirection::Front),
            ),
            (
                IVec3::new(0, 0, 1),
                BlockData::new(BlockId::OakPlanks, BlockDirection::Left),
            ),
            (
                IVec3::new(0, 0, 2),
                facing_block(BlockId::VehiclePropeller, IVec3::Y),
            ),
            (
                IVec3::new(0, 1, 0),
                BlockData::new(BlockId::ErgolTank, BlockDirection::Front),
            ),
        ];
        let pose = VehiclePose {
            translation: Vec3::new(3.5, 70.25, -8.0),
            rotation: bevy::math::Quat::from_rotation_y(0.4),
        };
        let mut world = ChunkMap::default();
        let mut vehicle = Vehicle::from_blocks(blocks.clone(), pose);
        vehicle.anchored = true;
        vehicle.gear_held = true;
        vehicle.chute_open = true;
        vehicle.fuel = 1600.0;
        let ergol = shared::vehicles::ergol::capacity(&vehicle) / 2.0;
        vehicle.set_ergol(ergol);
        vehicle.sky_anchor = IVec2::new(-3, 7);
        world.vehicles_mut().insert(VehicleId(42), vehicle);
        let numbers = SavedNumbers::open(None, None);
        save_vehicles(Some(tmp.path()), &world, &numbers.blocks);

        let mut loaded = ChunkMap::default();
        load_vehicles(tmp.path(), &mut loaded, &numbers.blocks);
        let vehicle = loaded.vehicles().get(VehicleId(42)).expect("loaded");
        assert_eq!(vehicle.pose, pose);
        assert!(vehicle.anchored && vehicle.gear_held && vehicle.chute_open);
        assert_eq!(vehicle.fuel, 1600.0);
        assert_eq!(vehicle.ergol(), ergol);
        assert_eq!(vehicle.sky_anchor, IVec2::new(-3, 7));
        assert_eq!(vehicle.blocks().collect::<Vec<_>>().len(), blocks.len());
        for (cell, block) in blocks {
            assert_eq!(vehicle.block(cell), Some(&block));
        }
    }

    #[test]
    fn a_world_whose_last_vehicle_is_gone_saves_none() {
        let tmp = tempfile::tempdir().unwrap();
        let numbers = SavedNumbers::open(None, None);
        let mut world = ChunkMap::default();
        world.vehicles_mut().insert(
            VehicleId(1),
            Vehicle::from_blocks(
                [(
                    IVec3::ZERO,
                    BlockData::new(BlockId::OakPlanks, BlockDirection::Front),
                )],
                VehiclePose::default(),
            ),
        );
        save_vehicles(Some(tmp.path()), &world, &numbers.blocks);
        world.vehicles_mut().remove(VehicleId(1));
        save_vehicles(Some(tmp.path()), &world, &numbers.blocks);
        let mut loaded = ChunkMap::default();
        load_vehicles(tmp.path(), &mut loaded, &numbers.blocks);
        assert!(loaded.vehicles().is_empty());
    }

    /// The bug caught: a ship's batteries empty after a save and a load.
    #[test]
    fn a_battery_aboard_keeps_its_charge_saved_and_loaded_back() {
        let tmp = tempfile::tempdir().unwrap();
        let numbers = SavedNumbers::open(None, None);
        let battery = BlockData::new(BlockId::Battery, BlockDirection::Front);
        // one in a chunk of the grid's other than the origin's
        let cells = [IVec3::ZERO, IVec3::new(-20, 3, 1)];
        let mut vehicle =
            Vehicle::from_blocks(cells.map(|cell| (cell, battery)), VehiclePose::default());
        for (k, cell) in cells.into_iter().enumerate() {
            let state = PowerCell {
                energy: 1000 * (k as u64 + 1),
                ..PowerCell::default()
            };
            vehicle.grid.insert_power_cell(cell, state);
        }
        let mut world = ChunkMap::default();
        world.vehicles_mut().insert(VehicleId(5), vehicle.clone());
        save_vehicles(Some(tmp.path()), &world, &numbers.blocks);

        let mut loaded = ChunkMap::default();
        load_vehicles(tmp.path(), &mut loaded, &numbers.blocks);
        let back = loaded.vehicles().get(VehicleId(5)).expect("loaded");
        for cell in cells {
            assert_eq!(
                back.grid.power_cell(cell),
                vehicle.grid.power_cell(cell),
                "{cell}"
            );
        }
    }

    /// The bug caught: a hold found empty, or weightless, after a restart of the server.
    #[test]
    fn a_hold_keeps_what_it_carries_saved_and_loaded_back() {
        let tmp = tempfile::tempdir().unwrap();
        let numbers = SavedNumbers::open(None, None);
        const FURNACE: IVec3 = IVec3::new(1, -1, 0);
        let blocks = [
            (
                FURNACE,
                BlockData::new(BlockId::LitFurnace, BlockDirection::Front),
            ),
            (
                IVec3::NEG_Y,
                BlockData::new(BlockId::VehicleCore, BlockDirection::Front),
            ),
            (IVec3::ZERO, facing_block(BlockId::CargoHold, IVec3::Y)),
            (
                IVec3::new(0, -2, 0),
                BlockData::new(BlockId::Chest, BlockDirection::Front),
            ),
        ];
        let mut vehicle = Vehicle::from_blocks(blocks, VehiclePose::default());
        let iron = |nb| shared::world::ItemStack {
            item_id: ItemId::IronIngot,
            item_type: ItemId::IronIngot.get_default_type(),
            nb,
        };
        let stores = cargo::stores(&vehicle);
        for (k, cell) in stores.iter().enumerate() {
            let held = cargo::contents_mut(&mut vehicle.grid, *cell).expect("a container");
            held.slots[k] = Some(iron(k as u32 + 1));
        }
        vehicle.weigh_cargo();
        let mass = vehicle.mass().mass;
        let burning = Furnace {
            fuel: Some(iron(2)),
            burn_left: 12,
            ..Default::default()
        };
        vehicle.grid.insert_furnace(FURNACE, burning.clone());
        let mut world = ChunkMap::default();
        world.vehicles_mut().insert(VehicleId(5), vehicle);
        save_vehicles(Some(tmp.path()), &world, &numbers.blocks);

        let mut loaded = ChunkMap::default();
        load_vehicles(tmp.path(), &mut loaded, &numbers.blocks);
        let back = loaded.vehicles().get(VehicleId(5)).expect("loaded");
        for (k, cell) in stores.iter().enumerate() {
            let held = back.grid.container(*cell).expect("its contents");
            assert_eq!(held.slots[k], Some(iron(k as u32 + 1)), "{cell}");
        }
        assert!((back.mass().mass - mass).abs() < 1e-3);
        assert_eq!(back.grid.furnace(FURNACE), Some(&burning));
    }

    /// The bug caught: the vehicles of a world saved before the furnaces aboard lost at its first
    /// load.
    #[test]
    fn the_vehicles_of_a_file_saved_before_the_furnaces_are_still_read() {
        let tmp = tempfile::tempdir().unwrap();
        let numbers = SavedNumbers::open(None, None);
        let planks = BlockData::new(BlockId::OakPlanks, BlockDirection::Front);
        let vehicle = Vehicle::from_blocks([(IVec3::ZERO, planks)], VehiclePose::default());
        let mut world = ChunkMap::default();
        world.vehicles_mut().insert(VehicleId(5), vehicle);
        save_vehicles(Some(tmp.path()), &world, &numbers.blocks);
        let path = tmp.path().join(VEHICLES_FILE);
        let now: StoredVehicles = shared::decode_stored(&std::fs::read(&path).unwrap()).unwrap();
        let old = StoredVehiclesV5 {
            version: VERSION_5,
            vehicles: now.vehicles,
            sky_anchors: now.sky_anchors,
            loads: now.loads,
        };
        std::fs::write(&path, shared::encode_stored(&old)).unwrap();
        let mut loaded = ChunkMap::default();
        load_vehicles(tmp.path(), &mut loaded, &numbers.blocks);
        assert!(loaded.vehicles().get(VehicleId(5)).is_some());
    }

    /// The bug caught: the vehicles of a world saved before the containers aboard lost at its
    /// first load, or under the Earth of another land.
    #[test]
    fn the_vehicles_of_a_file_saved_before_the_holds_are_still_read() {
        let tmp = tempfile::tempdir().unwrap();
        let numbers = SavedNumbers::open(None, None);
        let planks = BlockData::new(BlockId::OakPlanks, BlockDirection::Front);
        let vehicle = Vehicle::from_blocks([(IVec3::ZERO, planks)], VehiclePose::default());
        let old = StoredVehiclesV4 {
            version: VERSION_4,
            vehicles: vec![StoredVehicle {
                saved: SavedVehicle {
                    id: VehicleId(3),
                    chunks: vehicle
                        .chunks()
                        .into_iter()
                        .map(|(pos, chunk)| (pos, numbers.blocks.write(&chunk)))
                        .collect(),
                    pose: vehicle.pose,
                    velocity: Vec3::ZERO,
                    spin: Vec3::ZERO,
                    anchored: true,
                    fuel: 800.0,
                },
                ergol: 0.0,
                gear_held: true,
                chute_open: false,
                power_cells: Vec::new(),
            }],
            sky_anchors: vec![IVec2::new(4, -5)],
        };
        std::fs::write(tmp.path().join(VEHICLES_FILE), shared::encode_stored(&old)).unwrap();
        let mut loaded = ChunkMap::default();
        load_vehicles(tmp.path(), &mut loaded, &numbers.blocks);
        let vehicle = loaded.vehicles().get(VehicleId(3)).expect("loaded");
        assert_eq!(vehicle.block(IVec3::ZERO), Some(&planks));
        assert_eq!(vehicle.sky_anchor, IVec2::new(4, -5));
        assert!(vehicle.docked.is_none());
    }

    /// The bug caught: the vehicles of a world saved before the devices' cells lost at its first
    /// load, with their ergol.
    #[test]
    fn the_vehicles_of_a_file_saved_before_the_devices_cells_are_still_read() {
        let tmp = tempfile::tempdir().unwrap();
        let numbers = SavedNumbers::open(None, None);
        let planks = BlockData::new(BlockId::OakPlanks, BlockDirection::Front);
        let vehicle = Vehicle::from_blocks([(IVec3::ZERO, planks)], VehiclePose::default());
        let old = StoredVehiclesV2 {
            version: VERSION_2,
            vehicles: vec![StoredVehicleV2 {
                saved: SavedVehicle {
                    id: VehicleId(3),
                    chunks: vehicle
                        .chunks()
                        .into_iter()
                        .map(|(pos, chunk)| (pos, numbers.blocks.write(&chunk)))
                        .collect(),
                    pose: vehicle.pose,
                    velocity: Vec3::ZERO,
                    spin: Vec3::ZERO,
                    anchored: true,
                    fuel: 800.0,
                },
                ergol: 2.5,
                gear_held: true,
                chute_open: false,
            }],
        };
        std::fs::write(tmp.path().join(VEHICLES_FILE), shared::encode_stored(&old)).unwrap();
        let mut loaded = ChunkMap::default();
        load_vehicles(tmp.path(), &mut loaded, &numbers.blocks);
        let vehicle = loaded.vehicles().get(VehicleId(3)).expect("loaded");
        assert!(vehicle.anchored && vehicle.gear_held);
        assert_eq!(vehicle.fuel, 800.0);
        assert_eq!(vehicle.block(IVec3::ZERO), Some(&planks));
    }

    /// The bug caught: the vehicles of a world saved before the solar system lost at its first
    /// load, or with their batteries empty, or under the Earth of another land.
    #[test]
    fn the_vehicles_of_a_file_saved_before_the_solar_system_are_still_read() {
        let tmp = tempfile::tempdir().unwrap();
        let numbers = SavedNumbers::open(None, None);
        let battery = BlockData::new(BlockId::Battery, BlockDirection::Front);
        let pose = VehiclePose::at(Vec3::new(5000.0, 80.0, -9000.0));
        let vehicle = Vehicle::from_blocks([(IVec3::ZERO, battery)], pose);
        let charge = PowerCell {
            energy: 1234,
            ..PowerCell::default()
        };
        let old = StoredVehiclesV3 {
            version: VERSION_3,
            vehicles: vec![StoredVehicle {
                saved: SavedVehicle {
                    id: VehicleId(3),
                    chunks: vehicle
                        .chunks()
                        .into_iter()
                        .map(|(pos, chunk)| (pos, numbers.blocks.write(&chunk)))
                        .collect(),
                    pose,
                    velocity: Vec3::ZERO,
                    spin: Vec3::ZERO,
                    anchored: true,
                    fuel: 800.0,
                },
                ergol: 0.0,
                gear_held: true,
                chute_open: false,
                power_cells: vec![(IVec3::ZERO, charge)],
            }],
        };
        std::fs::write(tmp.path().join(VEHICLES_FILE), shared::encode_stored(&old)).unwrap();
        let mut loaded = ChunkMap::default();
        load_vehicles(tmp.path(), &mut loaded, &numbers.blocks);
        let vehicle = loaded.vehicles().get(VehicleId(3)).expect("loaded");
        assert!(vehicle.anchored && vehicle.gear_held);
        assert_eq!(vehicle.grid.power_cell(IVec3::ZERO), Some(&charge));
        assert_eq!(vehicle.sky_anchor, Solar::anchor_of(5000.0, -9000.0));
    }

    /// The bug caught: the vehicles of a world saved before the ergol lost at its first load.
    #[test]
    fn the_vehicles_of_a_file_saved_before_the_ergol_are_still_read() {
        let tmp = tempfile::tempdir().unwrap();
        let numbers = SavedNumbers::open(None, None);
        let planks = BlockData::new(BlockId::OakPlanks, BlockDirection::Front);
        let vehicle = Vehicle::from_blocks([(IVec3::ZERO, planks)], VehiclePose::default());
        let old = SavedVehicles {
            vehicles: [VehicleId(3), VehicleId(4)]
                .into_iter()
                .map(|id| SavedVehicle {
                    id,
                    chunks: vehicle
                        .chunks()
                        .into_iter()
                        .map(|(pos, chunk)| (pos, numbers.blocks.write(&chunk)))
                        .collect(),
                    pose: vehicle.pose,
                    velocity: Vec3::ZERO,
                    spin: Vec3::ZERO,
                    anchored: true,
                    fuel: 800.0,
                })
                .collect(),
        };
        std::fs::write(tmp.path().join(VEHICLES_FILE), shared::encode_stored(&old)).unwrap();
        let mut loaded = ChunkMap::default();
        load_vehicles(tmp.path(), &mut loaded, &numbers.blocks);
        for id in [VehicleId(3), VehicleId(4)] {
            let vehicle = loaded.vehicles().get(id).expect("loaded");
            assert!(vehicle.anchored && !vehicle.gear_held);
            assert_eq!(vehicle.fuel, 800.0);
            assert_eq!(vehicle.block(IVec3::ZERO), Some(&planks));
        }
    }
}
