//! The trains on the server (`docs/rfcs/trains.md`, lots 4 and 6). A train is one position along a
//! route of sections (`Route`): its cars, vehicles whose physics is left aside
//! (`Vehicle::on_rails`), are posed on it by their bogies. It always goes toward its head: one
//! that backs is turned round first (`Train::turn_round`), so that all the rest looks one way.
//!
//! Its throttle has notches, each a speed that its boilers hold as far as they pull, and stays
//! where it is put: a lone driver may leave the helm and walk through the train. It brakes by
//! itself for the end of the track, a block on it and the cars ahead, to which it couples when
//! they meet slowly. With a driver, the curves are the driver's to watch: too fast, the train
//! leaves the rails (`WorldRules::derailing`), and its cars are ordinary vehicles again.

pub mod command;
pub mod place;
mod route;
#[cfg(test)]
mod tests;
pub mod view;

use std::collections::HashMap;

use bevy::math::{IVec3, Quat, Vec3};
use shared::messages::PlayerId;
use shared::players::Player;
use shared::trains::{
    helm_way, CarShape, SavedCar, SavedTrain, BACK_NOTCHES, DERAILS, NOTCHES, NOTCH_SPEED,
};
use shared::vehicles::aboard::helm_of;
use shared::vehicles::{fuel, VehicleId, VehiclePose};
use shared::world::track::Section;
use shared::world::{global_block_to_chunk_pos, BlockHitbox, ChunkMap, Globes};

use crate::solo::vehicles::physics::STEP;
use route::{Curves, Route};

/// How hard a train brakes when it must, when its driver asks and when it is left alone, in
/// blocks/s², and how hard it counts on braking as it looks ahead.
const HARD_BRAKE: f32 = 5.0;
const BRAKE: f32 = 2.4;
const PARKING_BRAKE: f32 = 0.8;
const FORESEEN_BRAKE: f32 = 2.0;
/// What its wheels hold back, in blocks/s², and what a slope does.
const DRAG: f32 = 0.12;
const GRAVITY: f32 = 10.0;
/// How hard a boiler pulls one car, in blocks/s²: shared among the cars, and one more.
const PULL: f32 = 3.6;
/// The speed two cars couple at, in blocks/s, and how near they must be.
const COUPLING_SPEED: f32 = 1.6;
const COUPLING_REACH: f32 = 0.06;
/// The room left before what stops a train, in blocks.
const ROOM: f32 = 0.6;
/// The least a boiler pulls with, and the pressure it pulls at full from.
const FULL_FROM: f32 = 0.35;
/// How long a boiler takes to fill, and to empty at full throttle, in seconds.
const FILLS_IN: f32 = 18.0;
const EMPTIES_IN: f32 = 70.0;
/// How often a held key moves the throttle by a notch, in seconds.
const NOTCH_EVERY: f32 = 0.35;
/// How often the track ahead is looked at for blocks, in steps.
const LOOK_EVERY: u64 = 6;

/// A car of a train.
#[derive(Clone, Debug)]
pub struct Car {
    pub id: VehicleId,
    /// How far along the route the plane `z = 0` of its grid is.
    at: f32,
    /// Whether its front is toward the head of the train.
    pub ahead: bool,
    shape: CarShape,
    revision: u64,
    /// How full of steam its boilers are, from 0 to 1.
    pressure: f32,
}

impl Car {
    /// Where the place `z` of its grid is along the route.
    fn along(&self, z: f32) -> f32 {
        if self.ahead {
            self.at - z
        } else {
            self.at + z
        }
    }

    /// Its ends along the route: that toward the tail, then that toward the head.
    fn span(&self) -> (f32, f32) {
        let [a, b] = self.shape.ends.map(|z| self.along(z));
        (a.min(b), a.max(b))
    }

    /// Its coupler toward the head, or toward the tail, along the route.
    fn coupler(&self, head: bool) -> Option<f32> {
        let [front, back] = self.shape.couplers;
        let z = if head == self.ahead { front } else { back };
        z.map(|z| self.along(z))
    }
}

/// Cars coupled, the head first, on their route.
#[derive(Clone, Debug)]
pub struct Train {
    pub cars: Vec<Car>,
    route: Route,
    /// How fast it goes toward its head, in blocks/s: never back.
    pub speed: f32,
    /// The notch of its throttle: back below 0.
    pub notch: i8,
    /// The way chosen at the next switch: -1 left, 1 right.
    switch: i8,
    /// Whether its last driver burns no fuel, as in Creative.
    free: bool,
    /// The car beside which it was uncoupled: not coupled to again until they part.
    parted: Option<VehicleId>,
    /// How far ahead of its head a block stands on the track, as last looked at.
    blocked: Option<f32>,
    braking: bool,
    whistling: bool,
    /// The speed its track allows, here and ahead.
    limit: Option<f32>,
    /// How long until the key held moves the throttle again.
    notch_wait: f32,
}

/// What a driver asks of its train in a step.
#[derive(Clone, Copy, Debug, Default)]
struct Driving {
    /// The throttle key toward the head, or away from it.
    throttle: f32,
    turn: f32,
    brake: bool,
    whistle: bool,
    free: bool,
}

/// What happened to the trains in a step, for the players near to hear and see.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TrainEvent {
    Coupled(Vec3),
    Uncoupled(Vec3),
    Derailed(Vec3),
    /// A car that the player placed found no room on a track.
    NoRoom(PlayerId),
}

/// The trains of a world.
#[derive(Default, Clone, Debug)]
pub struct Trains {
    pub trains: Vec<Train>,
    /// The bogies and the crates of cars placed in the world since the last step, with who placed
    /// them and the way it looked.
    pub placed: Vec<(PlayerId, IVec3, Vec3)>,
    pub events: Vec<TrainEvent>,
    curves: Curves,
    steps: u64,
}

impl Train {
    /// A train of `car`, at rest.
    fn new(car: Car, route: Route) -> Self {
        Self {
            cars: vec![car],
            route,
            speed: 0.0,
            notch: 0,
            switch: 0,
            free: false,
            parted: None,
            blocked: None,
            braking: false,
            whistling: false,
            limit: None,
            notch_wait: 0.0,
        }
    }

    /// Its head and its tail along its route.
    fn head(&self) -> f32 {
        let ends = self.cars.iter().map(|car| car.span().1);
        ends.fold(f32::NEG_INFINITY, f32::max)
    }

    fn tail(&self) -> f32 {
        let ends = self.cars.iter().map(|car| car.span().0);
        ends.fold(f32::INFINITY, f32::min)
    }

    pub fn holds(&self, id: VehicleId) -> bool {
        self.cars.iter().any(|car| car.id == id)
    }

    /// Makes its tail its head.
    fn turn_round(&mut self) {
        let length = self.route.length();
        self.route.turn_round();
        for car in &mut self.cars {
            car.at = length - car.at;
            car.ahead = !car.ahead;
        }
        self.cars.reverse();
        self.notch = -self.notch;
        self.blocked = None;
    }

    /// Moves every car by `blocks` along the route.
    fn shift(&mut self, blocks: f32) {
        for car in &mut self.cars {
            car.at += blocks;
        }
    }

    /// Makes the route reach under the whole train, from the switches it takes on the way, and
    /// forgets what it left behind.
    fn lay_route(&mut self, chunks: &ChunkMap, curves: &mut Curves) {
        while self.route.length() < self.head() {
            match self.route.next(chunks, curves, self.switch) {
                Some((leg, forks)) => {
                    if forks {
                        self.switch = 0;
                    }
                    self.route.legs.push_back(leg);
                }
                None => break,
            }
        }
        while self.route.legs.len() > 1 && self.route.legs[0].length() < self.tail() - 1.0 {
            if let Some(leg) = self.route.legs.pop_front() {
                self.shift(-leg.length());
            }
        }
    }

    /// Where the car is in the world: its pose, on the sheet its front bogie is on.
    fn pose(&self, car: &Car, globes: &Globes) -> VehiclePose {
        let [front, back] = car.shape.bogies.map(|z| self.route.point(car.along(z)));
        let (front, back) = (front.on_sheet(globes), back.on_sheet(globes));
        let seam = globes.unfolding(front.at, back.at).unwrap_or_default();
        let ahead = if car.ahead { front.along } else { -front.along };
        car.shape.pose(front.at, seam.point(back.at), ahead)
    }

    /// How steep the track is under it: above 0 where it climbs.
    fn grade(&self) -> f32 {
        let slope = |car: &Car| {
            let (tail, head) = car.span();
            self.route.point((tail + head) / 2.0).along.y
        };
        self.cars.iter().map(slope).sum::<f32>() / self.cars.len() as f32
    }

    /// How hard its boilers pull, in blocks/s², over all its cars.
    fn pull(&self) -> f32 {
        let pulling = |car: &Car| {
            let full = (car.pressure / FULL_FROM).min(1.0);
            car.shape.boilers as f32 * if self.free { 1.0 } else { full }
        };
        PULL * self.cars.iter().map(pulling).sum::<f32>() / (self.cars.len() as f32 + 1.0)
    }

    /// Turns the keys of its driver into its throttle, its brake and its switch.
    fn drive(&mut self, driving: Option<Driving>) {
        let Some(asked) = driving else {
            self.whistling = false;
            self.notch_wait = 0.0;
            self.braking = self.notch <= 0;
            return;
        };
        self.free = asked.free;
        self.whistling = asked.whistle;
        self.braking = asked.brake;
        if asked.brake {
            self.notch = 0;
        }
        if asked.turn != 0.0 {
            self.switch = asked.turn.signum() as i8;
        }
        self.notch_wait -= STEP;
        if asked.throttle == 0.0 {
            self.notch_wait = 0.0;
            return;
        }
        let toward = asked.throttle.signum() as i8;
        // the throttle shut, the key the other way brakes until the train stands
        let against = self.speed > 0.0 && toward < 0 && self.notch <= 0;
        if against {
            self.braking = true;
            self.notch = 0;
            // and opens it back only on a new press
            self.notch_wait = f32::INFINITY;
        } else if self.notch_wait <= 0.0 && !asked.brake {
            self.notch_wait = NOTCH_EVERY;
            self.notch = (self.notch + toward).clamp(-BACK_NOTCHES, NOTCHES);
            // it stops at the shut throttle on its way back
            if self.notch == 0 {
                self.notch_wait = f32::INFINITY;
            }
        }
    }

    /// The speed it may go at, so as to be at `speed` in `blocks`.
    fn speed_before(speed: f32, blocks: f32) -> f32 {
        (speed * speed + 2.0 * FORESEEN_BRAKE * blocks.max(0.0)).sqrt()
    }
}

/// What stops a train: how far ahead of its head, and, when it is a car it may couple to, how far
/// the couplers are from each other.
struct Ahead {
    blocks: f32,
    coupling: Option<(usize, f32)>,
}

impl Trains {
    /// Moves every train by a step, and puts its cars where they are. `derailing` is the rule of
    /// the world.
    pub fn step<'a>(
        &mut self,
        chunks: &mut ChunkMap,
        players: impl Iterator<Item = &'a Player>,
        derailing: bool,
    ) {
        self.steps += 1;
        self.curves.follow(chunks);
        self.look_at_cars(chunks);
        if self.trains.is_empty() {
            return;
        }
        let drivers = drivers(chunks, players);
        self.uncouple_used(chunks);
        self.forget_parted(chunks);
        let derailed: Vec<bool> = (0..self.trains.len())
            .map(|i| {
                let driving = driving(&self.trains[i], &drivers);
                self.run(i, chunks, driving, derailing)
            })
            .collect();
        for i in (0..derailed.len()).rev().filter(|&i| derailed[i]) {
            self.derail(i, chunks);
        }
        self.couple(chunks);
        for train in &self.trains {
            pose_cars(train, chunks);
        }
    }

    /// Follows what was built and broken on the cars: one with no bogie left is no car any more,
    /// and one whose coupler went lets go.
    fn look_at_cars(&mut self, chunks: &mut ChunkMap) {
        let mut i = 0;
        while i < self.trains.len() {
            let train = &mut self.trains[i];
            let last = train.cars.len() - 1;
            // the joints undone, by the car after each, and the cars that are none any more
            let (mut undone, mut gone) = (Vec::new(), Vec::new());
            for (j, car) in train.cars.iter_mut().enumerate() {
                let vehicle = chunks.vehicles().get(car.id);
                if vehicle.is_some_and(|vehicle| vehicle.revision() == car.revision) {
                    continue;
                }
                let Some((vehicle, shape)) = vehicle.and_then(|v| Some((v, CarShape::of(v)?)))
                else {
                    gone.push(j);
                    undone.extend([j, j + 1]);
                    continue;
                };
                let held = [true, false].map(|head| car.coupler(head));
                car.revision = vehicle.revision();
                car.shape = shape;
                if j > 0 && car.coupler(true) != held[0] {
                    undone.push(j);
                }
                if j < last && car.coupler(false) != held[1] {
                    undone.push(j + 1);
                }
            }
            if undone.is_empty() {
                i += 1;
                continue;
            }
            let train = self.trains.remove(i);
            for &j in &gone {
                if let Some(vehicle) = chunks.vehicles_mut().get_mut(train.cars[j].id) {
                    vehicle.on_rails = false;
                }
            }
            let mut cars = Vec::new();
            for (j, car) in train.cars.iter().enumerate() {
                if undone.contains(&j) {
                    self.keep_part(&train, &mut cars);
                }
                if !gone.contains(&j) {
                    cars.push(car.clone());
                }
            }
            self.keep_part(&train, &mut cars);
        }
    }

    /// Makes a train of `cars`, taken from `train`, if there are any.
    fn keep_part(&mut self, train: &Train, cars: &mut Vec<Car>) {
        if !cars.is_empty() {
            let cars = std::mem::take(cars);
            self.trains.push(Train {
                cars,
                ..train.clone()
            });
        }
    }

    /// Parts the trains at the couplers the players used.
    fn uncouple_used(&mut self, chunks: &mut ChunkMap) {
        for i in 0..self.trains.len() {
            for j in 0..self.trains[i].cars.len() {
                let car = &self.trains[i].cars[j];
                let Some(vehicle) = chunks.vehicles_mut().get_mut(car.id) else {
                    continue;
                };
                let Some(cell) = vehicle.coupler_used.take() else {
                    continue;
                };
                let at = vehicle.pose.to_world(cell.as_vec3() + 0.5);
                let front = (cell.z as f32) < car.shape.bogies[0];
                // the number of cars before the joint
                let joint = if front == car.ahead { j } else { j + 1 };
                if self.part(i, joint) {
                    self.events.push(TrainEvent::Uncoupled(at));
                    break;
                }
            }
        }
    }

    /// Cuts the train `i` after its first `count` cars: false where there is no joint.
    fn part(&mut self, i: usize, count: usize) -> bool {
        let train = &mut self.trains[i];
        if count == 0 || count >= train.cars.len() {
            return false;
        }
        let mut rear = train.clone();
        rear.cars = train.cars.split_off(count);
        rear.parted = train.cars.last().map(|car| car.id);
        train.parted = rear.cars.first().map(|car| car.id);
        rear.blocked = None;
        // the throttle stays with the boilers
        let pulls = |train: &Train| train.cars.iter().any(|car| car.shape.boilers > 0);
        if !pulls(train) {
            train.notch = 0;
        }
        if !pulls(&rear) || pulls(train) {
            rear.notch = 0;
        }
        self.trains.push(rear);
        true
    }

    /// Lets the trains uncoupled couple again once they are apart.
    fn forget_parted(&mut self, chunks: &ChunkMap) {
        /// How far apart the cars' couplers are by then, in blocks.
        const APART: f32 = 2.0;
        let couplers = |id: VehicleId| -> Vec<Vec3> {
            let vehicle = chunks.vehicles().get(id);
            let shape = vehicle.and_then(CarShape::of);
            let points = vehicle.zip(shape).map(|(vehicle, shape)| {
                let couplers = shape.couplers.into_iter().flatten();
                couplers
                    .map(|z| vehicle.pose.to_world(Vec3::new(shape.x, shape.y, z)))
                    .collect()
            });
            points.unwrap_or_default()
        };
        for train in self.trains.iter_mut() {
            let Some(parted) = train.parted else {
                continue;
            };
            let theirs = couplers(parted);
            let near = [train.cars.first(), train.cars.last()]
                .into_iter()
                .flatten()
                .flat_map(|car| couplers(car.id))
                .any(|ours| {
                    theirs
                        .iter()
                        .any(|at| chunks.globes().distance(ours, *at) < APART)
                });
            if !near {
                train.parted = None;
            }
        }
    }

    /// Runs the train `i` for a step: whether it leaves the rails.
    fn run(
        &mut self,
        i: usize,
        chunks: &mut ChunkMap,
        driving: Option<Driving>,
        derailing: bool,
    ) -> bool {
        let train = &mut self.trains[i];
        train.drive(driving);
        if train.speed <= 0.0 && train.notch < 0 {
            train.turn_round();
        }
        steam(train, chunks);
        let wanted = f32::from(train.notch.max(0)) * NOTCH_SPEED;
        let pull = if train.notch > 0 { train.pull() } else { 0.0 };
        // a train at rest that nothing pulls looks at nothing
        if train.speed <= 0.0 && pull <= 0.0 {
            train.limit = None;
            return false;
        }
        let slope = GRAVITY * train.grade();
        let mut speed = train.speed;
        if speed < wanted && pull > 0.0 {
            // weaker as it goes faster
            let top = NOTCH_SPEED * f32::from(NOTCHES);
            speed += (pull * (1.0 - 0.7 * speed / top) - slope) * STEP;
            speed = speed.min(wanted.max(train.speed));
        } else if wanted > 0.0 && speed >= wanted {
            speed = wanted.max(speed - PARKING_BRAKE * STEP);
        } else {
            let brake = match (train.braking, driving.is_some()) {
                (true, true) => BRAKE + slope,
                (true, false) => PARKING_BRAKE.max(PARKING_BRAKE + slope),
                _ => DRAG + slope,
            };
            speed -= brake * STEP;
        }
        speed = speed.max(0.0);

        let reach = speed * speed / (2.0 * FORESEEN_BRAKE) + 12.0;
        let train = &self.trains[i];
        let ahead = train
            .route
            .ahead(chunks, &mut self.curves, train.switch, reach + train.head());
        let blocked = if self.steps.is_multiple_of(LOOK_EVERY) {
            let blocked = block_ahead(chunks, &ahead, train.head(), reach);
            self.trains[i].blocked = blocked;
            blocked
        } else {
            train.blocked
        };
        let train = &self.trains[i];
        let head = train.head();
        // the curves: here, then ahead
        let here = train.route.limit(train.tail(), head);
        let coming = ahead.limits(head);
        let allowed = coming
            .map(|(blocks, limit)| Train::speed_before(limit, blocks))
            .fold(here, f32::min);
        let mut most = f32::INFINITY;
        if driving.is_none() || !derailing {
            most = most.min(allowed);
        }
        if ahead.ends {
            most = most.min(Train::speed_before(0.0, ahead.length() - head - ROOM));
        }
        if let Some(blocks) = blocked {
            most = most.min(Train::speed_before(0.0, blocks - ROOM));
        }
        let other = self.ahead_of(i, &ahead);
        if let Some(other) = &other {
            most = most.min(match other.coupling {
                Some((_, gap)) => Train::speed_before(COUPLING_SPEED, gap),
                None => Train::speed_before(0.0, other.blocks - ROOM),
            });
        }
        let train = &mut self.trains[i];
        // less than a hair is at rest
        let most = if most < 0.05 { 0.0 } else { most };
        if speed > most {
            speed = most.max(speed - HARD_BRAKE * STEP);
            // what it foresaw leaves it the time; what appears on the track does not
            if most == 0.0 && speed < 0.5 {
                speed = 0.0;
            }
            // the way is shut: so is the throttle
            if speed == 0.0 && most == 0.0 {
                train.notch = 0;
            }
        }
        train.limit = (allowed < f32::from(u8::MAX)).then_some(allowed);
        let derails = derailing && driving.is_some() && speed > here * DERAILS;
        let gap = other.and_then(|other| other.coupling).map(|(_, gap)| gap);
        let gone = (speed * STEP).min(gap.unwrap_or(f32::INFINITY).max(0.0));
        train.speed = speed;
        train.shift(gone);
        train.blocked = train.blocked.map(|blocks| blocks - gone);
        train.lay_route(chunks, &mut self.curves);
        derails
    }

    /// The nearest car of another train on the track `ahead` of the train `i`.
    fn ahead_of(&self, i: usize, ahead: &route::Ahead) -> Option<Ahead> {
        let train = &self.trains[i];
        let head = train.head();
        let own = train.cars.first().and_then(|car| car.coupler(true));
        let mut nearest: Option<Ahead> = None;
        for (j, other) in self.trains.iter().enumerate().filter(|(j, _)| *j != i) {
            let ends = [(other.head(), true), (other.tail(), false)];
            for (end, is_head) in ends {
                let Some(there) = ahead.find(&other.route, end, head) else {
                    continue;
                };
                let blocks = there - head;
                // a train beside the head, on the way in of a switch, is in the way too
                if blocks < -1.5 || nearest.as_ref().is_some_and(|near| near.blocks <= blocks) {
                    continue;
                }
                let car = if is_head {
                    other.cars.first()
                } else {
                    other.cars.last()
                };
                let parted = car.is_some_and(|car| {
                    train.parted == Some(car.id)
                        || other.parted.is_some_and(|parted| train.holds(parted))
                });
                let coupling = car
                    .filter(|_| !parted)
                    .and_then(|car| ahead.find(&other.route, car.coupler(is_head)?, head))
                    .zip(own)
                    .map(|(there, own)| (j, there - own))
                    .filter(|(_, gap)| *gap > -0.5);
                nearest = Some(Ahead { blocks, coupling });
            }
        }
        nearest
    }

    /// Couples the trains that met.
    fn couple(&mut self, chunks: &ChunkMap) {
        let mut i = 0;
        while i < self.trains.len() {
            // a parked train is met, it does not meet
            let met = (self.trains[i].speed > 0.0)
                .then(|| {
                    let train = &self.trains[i];
                    let reach = train.head() + 2.0;
                    let ahead = train
                        .route
                        .ahead(chunks, &mut self.curves, train.switch, reach);
                    self.ahead_of(i, &ahead)
                })
                .flatten()
                .and_then(|ahead| ahead.coupling)
                .filter(|(_, gap)| gap.abs() <= COUPLING_REACH);
            match met {
                Some((j, gap)) => {
                    let joint = self.trains[i]
                        .cars
                        .first()
                        .and_then(|car| car.coupler(true));
                    let at = joint.map(|at| self.trains[i].route.point(at));
                    self.join(i, j, gap, chunks);
                    if let Some(at) = at {
                        let at = at.on_sheet(chunks.globes()).at;
                        self.events.push(TrainEvent::Coupled(at));
                    }
                    i = 0;
                }
                None => i += 1,
            }
        }
    }

    /// Puts the cars of the train `j`, `gap` ahead of the train `i`, at the head of this one.
    fn join(&mut self, i: usize, j: usize, gap: f32, chunks: &ChunkMap) {
        let mut other = self.trains[j].clone();
        let train = &mut self.trains[i];
        train.shift(gap);
        let reach = train.head() + 2.0;
        let ahead = train
            .route
            .ahead(chunks, &mut self.curves, train.switch, reach);
        // the other goes away from this one
        let from = train.head();
        let near = |other: &Train| {
            let tail = ahead.find(&other.route, other.tail(), from);
            let head = ahead.find(&other.route, other.head(), from);
            tail.unwrap_or(f32::INFINITY) < head.unwrap_or(f32::INFINITY)
        };
        if !near(&other) {
            other.turn_round();
        }
        let Some(tail) = ahead.find(&other.route, other.tail(), from) else {
            return;
        };
        let offset = tail - other.tail();
        let Some(route) = ahead.joined(&other.route, other.tail()) else {
            return;
        };
        other.shift(offset);
        let (ours, theirs) = (train.cars.len() as f32, other.cars.len() as f32);
        train.speed = (train.speed * ours + other.speed * theirs) / (ours + theirs);
        // the throttle is that of the one that pulls
        if train.notch == 0 {
            train.notch = other.notch;
            train.free |= other.free;
        }
        other.cars.append(&mut train.cars);
        train.cars = other.cars;
        train.route = route;
        train.blocked = None;
        train.parted = other.parted;
        self.trains.remove(j);
    }

    /// Takes the train `i` off its rails: its cars go on as ordinary vehicles.
    fn derail(&mut self, i: usize, chunks: &mut ChunkMap) {
        let train = self.trains.remove(i);
        pose_cars(&train, chunks);
        for car in &train.cars {
            if let Some(vehicle) = chunks.vehicles_mut().get_mut(car.id) {
                vehicle.on_rails = false;
                vehicle.anchored = false;
            }
        }
        let at = train.route.point(train.head()).on_sheet(chunks.globes()).at;
        self.events.push(TrainEvent::Derailed(at));
    }

    /// Whether a train stands on `section`, or is about to.
    pub fn is_on(&self, section: &Section) -> bool {
        self.trains
            .iter()
            .any(|train| train.route.legs.iter().any(|leg| leg.section == *section))
    }

    /// The trains as they are saved.
    pub fn to_saved(&self) -> Vec<SavedTrain> {
        let saved = |train: &Train| SavedTrain {
            cars: train
                .cars
                .iter()
                .map(|car| SavedCar {
                    id: car.id,
                    at: car.at,
                    ahead: car.ahead,
                    pressure: car.pressure,
                })
                .collect(),
            route: (train.route.legs.iter())
                .map(|leg| (leg.section, leg.forward))
                .collect(),
            speed: train.speed,
            notch: train.notch,
        };
        self.trains.iter().map(saved).collect()
    }

    /// The trains of a world loaded, whose vehicles and tracks are in `chunks`. A car whose
    /// vehicle or whose track is gone is an ordinary vehicle.
    pub fn load(saved: Vec<SavedTrain>, chunks: &mut ChunkMap) -> Self {
        let mut trains = Self::default();
        trains.curves.follow(chunks);
        for saved in saved {
            let Some(route) = Route::of(&saved.route, chunks, &mut trains.curves) else {
                continue;
            };
            let cars: Vec<Car> = (saved.cars.iter())
                .filter_map(|car| {
                    let vehicle = chunks.vehicles().get(car.id)?;
                    Some(Car {
                        id: car.id,
                        at: car.at,
                        ahead: car.ahead,
                        shape: CarShape::of(vehicle)?,
                        revision: vehicle.revision(),
                        pressure: car.pressure,
                    })
                })
                .collect();
            if cars.len() != saved.cars.len() || cars.is_empty() {
                continue;
            }
            for car in &cars {
                if let Some(vehicle) = chunks.vehicles_mut().get_mut(car.id) {
                    vehicle.on_rails = true;
                }
            }
            let mut train = Train::new(cars[0].clone(), route);
            train.cars = cars;
            train.speed = saved.speed;
            train.notch = saved.notch;
            trains.trains.push(train);
        }
        trains
    }
}

/// The vehicles driven, with what is asked of each and the way its helm looks.
fn drivers<'a>(
    chunks: &ChunkMap,
    players: impl Iterator<Item = &'a Player>,
) -> HashMap<VehicleId, (i8, Driving)> {
    players
        .filter(|player| !player.is_dead())
        .filter_map(|player| {
            let id = helm_of(player, chunks)?;
            let vehicle = chunks.vehicles().get(id).filter(|v| v.on_rails)?;
            let controls = vehicle.controls;
            let asked = Driving {
                throttle: controls.forward,
                turn: controls.turn,
                brake: controls.rise > 0.0,
                whistle: controls.rise < 0.0,
                free: vehicle.free_fuel,
            };
            Some((id, (helm_way(vehicle, player.sitting?.at), asked)))
        })
        .collect()
}

/// What the driver of `train` asks of it, seen from its head, its right being the driver's when it looks ahead: the first of its cars that has one.
fn driving(train: &Train, drivers: &HashMap<VehicleId, (i8, Driving)>) -> Option<Driving> {
    train.cars.iter().find_map(|car| {
        let &(way, asked) = drivers.get(&car.id)?;
        let toward = if car.ahead {
            f32::from(way)
        } else {
            -f32::from(way)
        };
        Some(Driving {
            throttle: asked.throttle * toward,
            turn: asked.turn * toward,
            ..asked
        })
    })
}

/// Fires the boilers of `train`, and takes the steam of a step out of them.
fn steam(train: &mut Train, chunks: &mut ChunkMap) {
    let drawn = f32::from(train.notch.abs()) / f32::from(NOTCHES);
    for car in train.cars.iter_mut().filter(|car| car.shape.boilers > 0) {
        let Some(vehicle) = chunks.vehicles_mut().get_mut(car.id) else {
            continue;
        };
        if train.free {
            car.pressure = 1.0;
            continue;
        }
        car.pressure = (car.pressure - drawn * STEP / EMPTIES_IN).max(0.0);
        if vehicle.fuel > 0.0 && car.pressure < 1.0 {
            car.pressure = (car.pressure + STEP / FILLS_IN).min(1.0);
            // as a furnace burns, for each boiler
            let burnt = car.shape.boilers as f32 * STEP * shared::WORLD_TICKS_PER_SECOND as f32;
            vehicle.fuel = (vehicle.fuel - burnt).clamp(0.0, fuel::MAX_FUEL);
        }
    }
}

/// How far past `head` the first block that stands on the track `ahead` is, over `reach` blocks.
fn block_ahead(chunks: &ChunkMap, ahead: &route::Ahead, head: f32, reach: f32) -> Option<f32> {
    let most = reach.min(ahead.length() - head);
    let met = (0..=most.max(0.0) as u32).map(|i| i as f32).find(|blocks| {
        let point = ahead.point(head + blocks);
        let side = point.along.cross(Vec3::Y).normalize_or(Vec3::X);
        [1.2, 2.2, 3.2].iter().any(|up| {
            [-2.0, -1.0, 0.0, 1.0, 2.0].iter().any(|aside| {
                let at = point.at + Vec3::Y * *up + side * *aside;
                let cell = at.floor().as_ivec3();
                // what is not loaded is not known: the land comes before the train
                chunks.is_chunk_loaded(global_block_to_chunk_pos(&cell))
                    && chunks
                        .get_block(cell)
                        .is_some_and(|block| block.get_hitbox() != BlockHitbox::None)
            })
        })
    });
    // it begins up to a block before the point found in it
    met.map(|blocks| blocks - 1.0)
}

/// Puts the cars of `train` where they are on its route, with the motion that took them there.
/// Past an edge of a round world, a car is left seen from the sheet it came from: the step of the
/// vehicles takes it over (`vehicles::physics`).
fn pose_cars(train: &Train, chunks: &mut ChunkMap) {
    let globes = chunks.globes().clone();
    for car in &train.cars {
        let mut pose = train.pose(car, &globes);
        let Some(vehicle) = chunks.vehicles_mut().get_mut(car.id) else {
            continue;
        };
        let centre = vehicle.mass().centre;
        let before = vehicle.pose;
        let was = before.to_world(centre);
        for seam in [
            globes.seam_at(pose.to_world(centre)),
            globes.unfolding(was, globes.point(pose.to_world(centre))),
        ]
        .into_iter()
        .flatten()
        {
            pose = pose.crossed(&seam.crossing(pose.to_world(centre)));
        }
        let moving = train.speed > 0.0;
        vehicle.velocity = if moving && vehicle.on_rails {
            ((pose.to_world(centre) - was) / STEP).clamp_length_max(2.0 * NOTCH_SPEED * 4.0)
        } else {
            Vec3::ZERO
        };
        vehicle.spin = if moving && vehicle.on_rails {
            spin(before.rotation, pose.rotation)
        } else {
            Vec3::ZERO
        };
        vehicle.pose = pose;
        vehicle.on_rails = true;
        vehicle.anchored = false;
    }
}

/// How fast a car turns that went from `before` to `after` in a step.
fn spin(before: Quat, after: Quat) -> Vec3 {
    let turn = after * before.inverse();
    // the short way round
    let turn = if turn.w < 0.0 { -turn } else { turn };
    turn.to_scaled_axis() / STEP
}
