//! Cars put on a track: a bogie or the crate of a ready car placed beside it, a car off its rails
//! put back on them, or one an operator asks for. The car goes where it was asked, or a little
//! along the track when another stands there, and couples to a car it comes against.

use bevy::math::{bounding::Aabb3d, IVec3, Vec3};
use bevy::platform::collections::HashMap;
use shared::messages::PlayerId;
use shared::players::Player;
use shared::trains::{CarShape, READY_CARS};
use shared::vehicles::blueprint::Blueprint;
use shared::vehicles::{Vehicle, VehicleId, VehiclePose, MAX_VEHICLES};
use shared::world::track_plan::nearest;
use shared::world::{BlockData, BlockDirection, BlockId, ChunkMap};

use super::route::Route;
use super::{pose_cars, Car, Train, TrainEvent, Trains};
use crate::solo::vehicles::command::new_id;

/// How far from a track a car is put on it.
pub const TRACK_REACH: f32 = 4.0;
/// How far along the track a car goes to find room, in blocks.
const SLIDE: i32 = 48;
/// How near to another's a car's coupler couples as it is put there, in blocks.
const BESIDE: f32 = 1.6;

/// The blocks of the ready cars, by name.
const CARS: [(&str, &str); 4] = [
    (
        "locomotive",
        include_str!("../../../../../assets/trains/locomotive.ron"),
    ),
    (
        "coach",
        include_str!("../../../../../assets/trains/coach.ron"),
    ),
    (
        "sleeping_car",
        include_str!("../../../../../assets/trains/sleeping_car.ron"),
    ),
    (
        "freight_car",
        include_str!("../../../../../assets/trains/freight_car.ron"),
    ),
];

/// The blocks of the ready car `name`, none when there is no such car.
pub fn ready_car(name: &str) -> Option<Vec<(IVec3, BlockData)>> {
    let (_, text) = CARS.iter().find(|(car, _)| *car == name)?;
    Blueprint::parse(text).ok()?.blocks().ok()
}

/// Whether `id`, placed by a track, becomes a car.
pub fn is_car(id: BlockId) -> bool {
    id == BlockId::Bogie || READY_CARS.iter().any(|(_, crate_of)| *crate_of == id)
}

/// The blocks of the car that `id`, placed on a track, becomes: none for another block.
pub fn car_of(id: BlockId) -> Option<Vec<(IVec3, BlockData)>> {
    if id == BlockId::Bogie {
        return Some(vec![(
            IVec3::ZERO,
            BlockData::new(id, BlockDirection::Front),
        )]);
    }
    let (name, _) = READY_CARS.iter().find(|(_, crate_of)| *crate_of == id)?;
    ready_car(name)
}

impl Trains {
    /// Makes cars of the bogies and of the crates placed by a track since the last step. One with
    /// no track near, or no room on it, stays the block it is, and whoever placed it is told.
    pub fn settle(&mut self, chunks: &mut ChunkMap, players: &mut HashMap<PlayerId, Player>) {
        for (player, cell, look) in std::mem::take(&mut self.placed) {
            let Some(block) = chunks.get_block(cell).copied() else {
                continue;
            };
            let Some(blocks) = car_of(block.id) else {
                continue;
            };
            chunks.remove_block(cell);
            match self.found(chunks, blocks, cell.as_vec3() + 0.5, look) {
                Some(id) => {
                    for player in players.values_mut() {
                        step_aside(player, chunks, id);
                    }
                }
                None => {
                    chunks.set_block(cell, block);
                    self.events.push(TrainEvent::NoRoom(player));
                }
            }
        }
    }

    /// Puts `blocks`, a car, on the track by `at`, its front the way of `look`: its vehicle, or
    /// none when no track is near or there is no room on it.
    pub fn found(
        &mut self,
        chunks: &mut ChunkMap,
        blocks: Vec<(IVec3, BlockData)>,
        at: Vec3,
        look: Vec3,
    ) -> Option<VehicleId> {
        if chunks.vehicles().len() >= MAX_VEHICLES {
            return None;
        }
        let vehicle = Vehicle::from_blocks(blocks, VehiclePose::at(at));
        let id = new_id(chunks);
        chunks.vehicles_mut().insert(id, vehicle);
        if self.put(chunks, id, (at, TRACK_REACH), look) {
            Some(id)
        } else {
            chunks.vehicles_mut().remove(id);
            None
        }
    }

    /// Puts the vehicle `id` on the track nearest to a point, within a reach of it, its front the
    /// way of `look`: false when it has no bogie, no track is near or there is no room on it.
    pub fn put(
        &mut self,
        chunks: &mut ChunkMap,
        id: VehicleId,
        (at, reach): (Vec3, f32),
        look: Vec3,
    ) -> bool {
        self.curves.follow(chunks);
        let Some((section, along, point)) = nearest(chunks.tracks(), chunks.globes(), at, reach)
        else {
            return false;
        };
        let Some((shape, revision)) = chunks
            .vehicles()
            .get(id)
            .and_then(|vehicle| Some((CarShape::of(vehicle)?, vehicle.revision())))
        else {
            return false;
        };
        let forward = point.along.dot(look) >= 0.0;
        let Some(route) = Route::of(&[(section, forward)], chunks, &mut self.curves) else {
            return false;
        };
        let middle = (shape.ends[0] + shape.ends[1]) / 2.0;
        let along = if forward {
            along
        } else {
            route.length() - along
        };
        let car = Car {
            id,
            at: along + middle,
            ahead: true,
            shape,
            revision,
            pressure: 0.0,
        };
        let mut train = Train::new(car, route);
        // the track on both sides of it, where it may have to go
        for _ in 0..2 {
            let length = train.head() + SLIDE as f32;
            while train.route.length() < length {
                match train.route.next(chunks, &mut self.curves, 0) {
                    Some((leg, _)) => train.route.legs.push_back(leg),
                    None => break,
                }
            }
            train.turn_round();
        }
        let offsets = (0..=2 * SLIDE).flat_map(|i| [i as f32 / 2.0, -i as f32 / 2.0]);
        let free = offsets.into_iter().find(|offset| {
            let mut there = train.clone();
            there.shift(*offset);
            there.tail() >= 0.0
                && there.head() <= there.route.length()
                && self.trains.iter().all(|other| !overlap(&there, other))
        });
        let Some(offset) = free else {
            return false;
        };
        train.shift(offset);
        self.trains.push(train);
        self.couple_beside(self.trains.len() - 1, chunks);
        for train in self.trains.iter().filter(|train| train.holds(id)) {
            pose_cars(train, chunks);
        }
        true
    }

    /// Couples the train `i`, just put on the track, to those at rest whose couplers are against
    /// its own.
    fn couple_beside(&mut self, mut i: usize, chunks: &ChunkMap) {
        let id = self.trains[i].cars[0].id;
        for _ in 0..2 {
            let train = &self.trains[i];
            let reach = train.head() + 4.0;
            let ahead = train.route.ahead(chunks, &mut self.curves, 0, reach);
            let met = self
                .ahead_of(i, &ahead)
                .and_then(|ahead| ahead.coupling)
                .filter(|(j, gap)| *gap <= BESIDE && self.trains[*j].speed == 0.0);
            if let Some((j, gap)) = met {
                self.join(i, j, gap, chunks);
                i = (self.trains.iter().position(|train| train.holds(id))).unwrap_or(0);
                return self.turn_and_couple(i, chunks);
            }
            self.trains[i].turn_round();
        }
    }

    /// Couples the other end of the train `i` too, when it fills the gap between two others.
    fn turn_and_couple(&mut self, i: usize, chunks: &ChunkMap) {
        self.trains[i].turn_round();
        let train = &self.trains[i];
        let reach = train.head() + 4.0;
        let ahead = train.route.ahead(chunks, &mut self.curves, 0, reach);
        let met = self
            .ahead_of(i, &ahead)
            .and_then(|ahead| ahead.coupling)
            .filter(|(j, gap)| gap.abs() <= 0.1 && self.trains[*j].speed == 0.0);
        if let Some((j, gap)) = met {
            self.join(i, j, gap, chunks);
        }
    }

    /// Takes the vehicle `id` out of its train: the cars on each side are trains of their own.
    pub fn take_off(&mut self, chunks: &mut ChunkMap, id: VehicleId) {
        chunks.vehicles_mut().remove(id);
        self.look_at_cars(chunks);
    }
}

/// Whether `train` would stand in `other`: but for two couplers, which lie one over the other.
fn overlap(train: &Train, other: &Train) -> bool {
    let here = train.route.as_ahead();
    other.cars.iter().any(|car| {
        let (tail, head) = car.span();
        let ends = [tail, head].map(|at| here.find(&other.route, at, f32::NEG_INFINITY));
        let (low, high) = match ends {
            [None, None] => return false,
            // one end of it is on another track
            [Some(at), None] | [None, Some(at)] => (at - 1.0, at + 1.0),
            [Some(a), Some(b)] => (a.min(b), a.max(b)),
        };
        let coupled = |car: &Car| car.shape.couplers.iter().any(Option::is_some);
        let shared = if coupled(car) && coupled(&train.cars[0]) {
            1.0
        } else {
            0.0
        };
        train.tail() < high - shared && train.head() > low + shared
    })
}

/// Puts `player`, when the car `id` was put where it stands, beside the track.
pub fn step_aside(player: &mut Player, chunks: &ChunkMap, id: VehicleId) {
    let Some(vehicle) = chunks.vehicles().get(id) else {
        return;
    };
    let Some((lo, hi)) = vehicle.bounds() else {
        return;
    };
    let mut local = vehicle.pose.to_local(player.position);
    let inside = |local: Vec3| {
        let body = Aabb3d::new(local, player.half_size());
        vehicle.grid.check_collision_box(&body)
    };
    if !inside(local) {
        return;
    }
    let (left, right) = (lo.x as f32 - 0.4, hi.x as f32 + 1.4);
    local.x = if local.x - left < right - local.x {
        left
    } else {
        right
    };
    player.position = vehicle.pose.to_world(local);
}
