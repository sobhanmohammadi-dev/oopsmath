//! The docking ports and the connectors (`docs/rfcs/ship-modules.md`, Stations, Connectors): a
//! ship that comes slowly with its
//! port against that of an anchored vehicle, a station, is drawn into line and held to it, as by
//! a landing gear: any throttle lets go. Held, its batteries and its tanks fill from those of the
//! station, and its crew walks through the two ports.
//!
//! A connector draws from farther, any vehicle that is not heavier, and only holds in line: its
//! pilot locks it (`Vehicle::locking`), and no throttle lets go of it then. What goes through it is
//! the work of `links`.

use std::collections::HashMap;

use bevy::math::{Mat3, Quat, Vec3};
use shared::vehicles::links::{self, Link};
use shared::vehicles::parts::{Part, PartKind};
use shared::vehicles::{ergol, modules, Vehicle, VehicleId, VehiclePose};
use shared::world::power::PowerKind;
use shared::world::ChunkMap;

/// How near the mouths of two ports draw each other, in blocks, how well they must face each
/// other (the cosine of their angle) and how slowly they must meet, in blocks a second.
const REACH: f32 = 2.2;
const FACING: f32 = 0.9;
const SPEED: f32 = 4.0;
/// How far a ship that undocked goes before its port draws another again.
const CLEAR: f32 = 5.0;
/// How long two ports take to line up, in steps, and how much of the gap they close at each.
const LINING_UP: u32 = 45;
const CLOSING: f32 = 0.12;
/// What a docked ship takes of its station at each world tick: energy, in mJ (40 kW), and ergol.
const ENERGY_PER_TICK: u64 = 2_000_000;
const ERGOL_PER_TICK: f32 = 5.0;

/// A port of a vehicle: the middle of its mouth and its axes (`x` across, `y` out, `z` up), in
/// the grid.
#[derive(Clone, Copy, Debug)]
struct Port {
    cell: bevy::math::IVec3,
    mouth: Vec3,
    axes: Mat3,
    connector: bool,
}

impl Port {
    fn of(vehicle: &Vehicle, part: &Part) -> Option<Self> {
        let axes = modules::axes(vehicle.block(part.cell)?);
        let connector = part.kind == PartKind::Connector;
        Some(Self {
            cell: part.cell,
            mouth: links::mouth(vehicle, part.cell)?.0,
            axes,
            connector,
        })
    }
}

/// The docking of the ships of a world: those whose ports draw each other, for how long, and
/// those that just left one.
#[derive(Default)]
pub struct Docking {
    lining_up: HashMap<VehicleId, u32>,
    leaving: HashMap<VehicleId, Vec3>,
}

/// The pose of a ship whose port `own` is held against the port `to` of a vehicle at `station`,
/// turned about their axis by the quarter nearest to how it is at `pose`.
fn docked_pose(pose: &VehiclePose, own: &Port, station: &VehiclePose, to: &Port) -> VehiclePose {
    let out = -station.dir_to_world(to.axes.y_axis);
    let up = pose.dir_to_world(own.axes.z_axis);
    let theirs = station.dir_to_world(to.axes.z_axis);
    let across = station.dir_to_world(to.axes.x_axis);
    let up = [theirs, -theirs, across, -across]
        .into_iter()
        .max_by(|a, b| a.dot(up).total_cmp(&b.dot(up)))
        .unwrap_or(theirs);
    let wanted = Mat3::from_cols(out.cross(up), out, up);
    let rotation = Quat::from_mat3(&(wanted * own.axes.transpose())).normalize();
    VehiclePose {
        translation: station.to_world(to.mouth) - rotation * own.mouth,
        rotation,
    }
}

/// A step of the docking of the vehicles of `chunks`, whose parts `parts` gives: the ships whose
/// pose it sets, to move their bodies with them.
pub fn step(
    docking: &mut Docking,
    chunks: &mut ChunkMap,
    parts: &dyn Fn(VehicleId) -> Vec<Part>,
) -> Vec<VehicleId> {
    let mut ports: Vec<(VehicleId, Vec<Port>)> = Vec::new();
    for (id, vehicle) in chunks.vehicles().iter() {
        let found: Vec<Port> = parts(id)
            .iter()
            .filter(|part| matches!(part.kind, PartKind::Dock | PartKind::Connector))
            .filter_map(|part| Port::of(vehicle, part))
            .collect();
        if !found.is_empty() {
            ports.push((id, found));
        }
    }
    // the ships let go: by their throttle, their hand or the loss of their station
    for (id, vehicle) in chunks.vehicles().iter() {
        if let Some((station, own, to)) = vehicle.docked {
            let held = chunks.vehicles().get(station).is_some_and(|v| v.anchored);
            // the port or the connector may be gone too, its vehicle still there
            let both = held
                && [(id, own), (station, to)].iter().all(|(id, cell)| {
                    let of = ports.iter().find(|(of, _)| of == id);
                    of.is_some_and(|(_, ports)| ports.iter().any(|port| port.cell == *cell))
                });
            if !vehicle.anchored || !both {
                let at = vehicle.pose.to_world(own.as_vec3());
                docking.leaving.insert(id, at);
            }
        }
    }
    let leaving: Vec<VehicleId> = docking.leaving.keys().copied().collect();
    for id in leaving {
        match chunks.vehicles_mut().get_mut(id) {
            None => {
                docking.leaving.remove(&id);
            }
            Some(vehicle) => {
                if vehicle.docked.take().is_some() && vehicle.gear_held {
                    vehicle.anchored = false;
                    vehicle.gear_held = false;
                }
                let from = docking.leaving[&id];
                let near =
                    |port: &Port| vehicle.pose.to_world(port.cell.as_vec3()).distance(from) < CLEAR;
                let still = ports
                    .iter()
                    .find(|(other, _)| *other == id)
                    .is_some_and(|(_, ports)| ports.iter().any(near));
                if !still {
                    docking.leaving.remove(&id);
                }
            }
        }
    }
    let mut met: Vec<Met> = Vec::new();
    let in_use: Vec<(VehicleId, bevy::math::IVec3)> = chunks
        .vehicles()
        .iter()
        .filter_map(|(id, vehicle)| Some((id, vehicle.docked?)))
        .flat_map(|(id, (station, own, to))| [(id, own), (station, to)])
        .collect();
    for (id, own) in &ports {
        let Some(ship) = chunks.vehicles().get(*id) else {
            continue;
        };
        // one on its legs is drawn only once its pilot asks for it
        let on_legs = ship.anchored && ship.gear_held && has_helm(ship);
        let moves = !ship.anchored || on_legs;
        if !moves
            || ship.docked.is_some()
            || !ship.controls.is_idle()
            || docking.leaving.contains_key(id)
        {
            continue;
        }
        let found = ports
            .iter()
            .filter(|(other, _)| other != id)
            .filter_map(|(other, ports)| Some((*other, chunks.vehicles().get(*other)?, ports)))
            .flat_map(|(other, station, theirs)| {
                theirs
                    .iter()
                    .flat_map(move |to| own.iter().map(move |own| (other, station, *own, *to)))
            })
            .filter(|(other, station, own, to)| {
                own.connector == to.connector
                    && !in_use.contains(&(*other, to.cell))
                    && !in_use.contains(&(*id, own.cell))
                    && if own.connector {
                        // of two that fly, the lighter comes
                        station.anchored || (station.mass().mass, *other) > (ship.mass().mass, *id)
                    } else {
                        station.anchored && station.docked.is_none() && !on_legs
                    }
            })
            .filter_map(|(other, station, own, to)| {
                let (reach, facing) = if own.connector {
                    (links::REACH, links::FACING)
                } else {
                    (REACH, FACING)
                };
                let mouth = ship.pose.to_world(own.mouth);
                let out = ship.pose.dir_to_world(own.axes.y_axis);
                let apart = mouth.distance(station.pose.to_world(to.mouth));
                (apart < reach
                    && out.dot(station.pose.dir_to_world(to.axes.y_axis)) < -facing
                    && (ship.velocity - station.velocity).length() < SPEED)
                    .then_some((apart, other, station, own, to))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, other, station, own, to)) = found {
            met.push(Met {
                ship: *id,
                station: other,
                link: (other, own.cell, to.cell),
                pose: docked_pose(&ship.pose, &own, &station.pose, &to),
                velocity: station.velocity,
                connector: own.connector,
                still: on_legs && !ship.locking,
            });
        }
    }
    docking
        .lining_up
        .retain(|id, _| met.iter().any(|met| met.ship == *id && !met.still));
    for (id, vehicle) in chunks.vehicles_mut().iter_mut() {
        let near = met.iter().find(|met| met.ship == id && met.connector);
        vehicle.pulled = near.map(|met| met.link);
        vehicle.locking &= near.is_some();
    }
    let mut set = Vec::new();
    for met in met.into_iter().filter(|met| !met.still) {
        let Some(ship) = chunks.vehicles_mut().get_mut(met.ship) else {
            continue;
        };
        let steps = docking.lining_up.entry(met.ship).or_insert(0);
        *steps += 1;
        ship.velocity = met.velocity;
        ship.spin = Vec3::ZERO;
        if *steps < LINING_UP {
            ship.pose.translation = ship.pose.translation.lerp(met.pose.translation, CLOSING);
            ship.pose.rotation = ship.pose.rotation.slerp(met.pose.rotation, CLOSING);
        } else {
            ship.pose = met.pose;
        }
        if *steps >= LINING_UP && (!met.connector || ship.locking) {
            ship.velocity = Vec3::ZERO;
            ship.anchored = true;
            ship.gear_held = true;
            ship.docked = Some(met.link);
            ship.pulled = None;
            ship.locking = false;
            docking.lining_up.remove(&met.ship);
            // the one it came to is held with it, until its pilot leaves
            if let Some(station) = chunks.vehicles_mut().get_mut(met.station) {
                if !station.anchored {
                    station.anchored = true;
                    station.gear_held = true;
                    station.velocity = Vec3::ZERO;
                    station.spin = Vec3::ZERO;
                }
            }
        }
        set.push(met.ship);
    }
    set
}

/// A ship whose port or connector meets that of another vehicle, and where that one wants it.
struct Met {
    ship: VehicleId,
    station: VehicleId,
    link: Link,
    pose: VehiclePose,
    velocity: Vec3,
    connector: bool,
    /// Whether it stays where it is: on its legs, its pilot not asking for the lock.
    still: bool,
}

/// Whether someone can fly `vehicle`.
fn has_helm(vehicle: &Vehicle) -> bool {
    vehicle
        .blocks()
        .any(|(_, block)| PartKind::of(block.id) == Some(PartKind::Helm))
}

/// The vehicles their connectors hold, which no throttle frees.
pub fn coupled(chunks: &ChunkMap) -> Vec<VehicleId> {
    chunks
        .vehicles()
        .iter()
        .filter(|(_, vehicle)| links::is_coupled(vehicle))
        .filter_map(|(id, vehicle)| Some([id, vehicle.docked?.0]))
        .flatten()
        .collect()
}

/// The energy the batteries of `vehicle` hold and the most they hold, in mJ.
pub(super) fn stored(vehicle: &Vehicle) -> (u64, u64) {
    batteries(vehicle)
        .iter()
        .fold((0, 0), |(held, most), &(cell, capacity)| {
            let energy = vehicle
                .grid
                .power_cell(cell)
                .map_or(0, |state| state.energy);
            (held + energy.min(capacity), most + capacity)
        })
}

fn batteries(vehicle: &Vehicle) -> Vec<(bevy::math::IVec3, u64)> {
    vehicle
        .blocks()
        .filter(|(_, block)| {
            block.id.power() == Some(PowerKind::Battery) && !modules::is_faulty(block)
        })
        .map(|(cell, block)| (cell, block.id.power_props().capacity))
        .collect()
}

/// Gives `energy` to the batteries of `vehicle` (takes it when negative), the first first.
pub(super) fn pour(vehicle: &mut Vehicle, energy: i64) {
    let mut left = energy;
    for (cell, capacity) in batteries(vehicle) {
        let mut state = vehicle.grid.power_cell(cell).copied().unwrap_or_default();
        let held = state.energy as i64;
        let after = (held + left).clamp(0, capacity as i64);
        left -= after - held;
        state.energy = after as u64;
        vehicle.grid.insert_power_cell(cell, state);
    }
}

/// A world tick of what the docked ships take of their stations.
pub fn refill(chunks: &mut ChunkMap) {
    let docked: Vec<(VehicleId, VehicleId)> = chunks
        .vehicles()
        .iter()
        // a connector gives what its pilot asks (`links`)
        .filter(|(_, vehicle)| !links::is_coupled(vehicle))
        .filter_map(|(id, vehicle)| Some((id, vehicle.docked?.0)))
        .collect();
    for (ship_id, station_id) in docked {
        let Some((ship, station)) = chunks
            .vehicles()
            .get(ship_id)
            .zip(chunks.vehicles().get(station_id))
        else {
            continue;
        };
        let ((held, most), (spare, _)) = (stored(ship), stored(station));
        let energy = (most - held).min(spare).min(ENERGY_PER_TICK);
        let room = ergol::capacity(ship) - ship.ergol();
        let poured = room.min(station.ergol()).clamp(0.0, ERGOL_PER_TICK);
        for (id, sign) in [(ship_id, 1.0), (station_id, -1.0)] {
            if let Some(vehicle) = chunks.vehicles_mut().get_mut(id) {
                if energy > 0 {
                    pour(vehicle, energy as i64 * sign as i64);
                }
                if poured > 0.0 {
                    vehicle.set_ergol(vehicle.ergol() + poured * sign);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::IVec3;
    use shared::vehicles::parts::{facing_block, parts_of};
    use shared::vehicles::Controls;
    use shared::world::BlockId;

    const SHIP: VehicleId = VehicleId(1);
    const STATION: VehicleId = VehicleId(2);

    /// A port on a tank and a service section.
    fn craft(pose: VehiclePose) -> Vehicle {
        Vehicle::from_blocks(
            [
                (
                    IVec3::ZERO,
                    facing_block(BlockId::ServiceSection, IVec3::NEG_Z),
                ),
                (
                    IVec3::new(0, 0, 4),
                    facing_block(BlockId::TankSection, IVec3::NEG_Z),
                ),
                (
                    IVec3::new(0, -2, -3),
                    facing_block(BlockId::DockingPort, IVec3::NEG_Z),
                ),
            ],
            pose,
        )
    }

    fn near() -> ChunkMap {
        let mut chunks = ChunkMap::default();
        let mut station = craft(VehiclePose::default());
        station.anchored = true;
        station.set_ergol(f32::INFINITY);
        pour(&mut station, i64::MAX / 4);
        // before it, the other way round, a little off and askew
        let turn = Quat::from_rotation_y(std::f32::consts::PI + 0.1);
        let ship = craft(VehiclePose {
            translation: Vec3::new(1.6, 0.4, -9.6),
            rotation: turn,
        });
        chunks.vehicles_mut().insert(STATION, station);
        chunks.vehicles_mut().insert(SHIP, ship);
        chunks
    }

    fn run(docking: &mut Docking, chunks: &mut ChunkMap, steps: usize) {
        for _ in 0..steps {
            let parts: HashMap<VehicleId, Vec<Part>> = chunks
                .vehicles()
                .iter()
                .map(|(id, vehicle)| (id, parts_of(vehicle.blocks())))
                .collect();
            step(docking, chunks, &|id| parts[&id].clone());
        }
    }

    /// The bug caught: two ports held askew, apart or one in the other, or a ship its throttle
    /// does not free, or that is caught again as it leaves.
    #[test]
    fn a_ship_at_rest_before_a_port_docks_in_line_and_leaves_by_its_throttle() {
        let (mut docking, mut chunks) = (Docking::default(), near());
        run(&mut docking, &mut chunks, LINING_UP as usize + 1);
        let vehicles = chunks.vehicles();
        let (ship, station) = (vehicles.get(SHIP).unwrap(), vehicles.get(STATION).unwrap());
        let (found, own, to) = ship.docked.expect("docked");
        assert_eq!(found, STATION);
        assert!(ship.anchored);
        let port = |vehicle: &Vehicle, cell| {
            let parts = parts_of(vehicle.blocks());
            let part = *parts.iter().find(|part| part.cell == cell).unwrap();
            Port::of(vehicle, &part).unwrap()
        };
        let (own, to) = (port(ship, own), port(station, to));
        assert!(
            ship.pose
                .to_world(own.mouth)
                .distance(station.pose.to_world(to.mouth))
                < 1e-3
        );
        let ship = chunks.vehicles_mut().get_mut(SHIP).unwrap();
        // what the gear does when a throttle opens
        ship.controls = Controls {
            rise: 1.0,
            ..Controls::IDLE
        };
        (ship.anchored, ship.gear_held) = (false, false);
        run(&mut docking, &mut chunks, 1);
        assert!(chunks.vehicles().get(SHIP).unwrap().docked.is_none());
        chunks.vehicles_mut().get_mut(SHIP).unwrap().controls = Controls::IDLE;
        run(&mut docking, &mut chunks, LINING_UP as usize + 1);
        assert!(
            chunks.vehicles().get(SHIP).unwrap().docked.is_none(),
            "not caught again as it leaves"
        );
    }

    #[test]
    fn a_docked_ship_fills_from_its_station_and_nothing_is_made_or_lost() {
        let (mut docking, mut chunks) = (Docking::default(), near());
        run(&mut docking, &mut chunks, LINING_UP as usize + 1);
        let total = |chunks: &ChunkMap| {
            chunks
                .vehicles()
                .iter()
                .fold((0, 0.0), |(energy, ergol), (_, vehicle)| {
                    (energy + stored(vehicle).0, ergol + vehicle.ergol())
                })
        };
        let before = total(&chunks);
        for _ in 0..50 {
            refill(&mut chunks);
        }
        let after = total(&chunks);
        assert_eq!(before.0, after.0);
        assert!((before.1 - after.1).abs() < 0.1);
        let ship = chunks.vehicles().get(SHIP).unwrap();
        assert!(stored(ship).0 > 0 && ship.ergol() > 0.0);
    }
}
