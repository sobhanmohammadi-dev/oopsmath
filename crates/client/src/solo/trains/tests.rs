use super::place::{is_car, ready_car};
use super::*;
use bevy::prelude::Transform;
use shared::players::sitting::Seat;
use shared::trains::{aside, cells, READY_CARS};
use shared::vehicles::aboard::Deck;
use shared::world::track::TrackPoint;
use shared::world::track_plan::{lay, nearest, plan};
use shared::world::{BlockData, BlockDirection, BlockId, Sheets};

const START: TrackPoint = TrackPoint {
    at: Vec3::new(0.5, 64.0, 0.5),
    along: Vec3::NEG_Z,
};

/// A world with a track from `START` through each of `points`.
fn world(points: &[Vec3]) -> ChunkMap {
    let mut chunks = ChunkMap::default();
    lay_through(&mut chunks, START, points);
    chunks
}

fn lay_through(chunks: &mut ChunkMap, mut from: TrackPoint, points: &[Vec3]) {
    let globes = chunks.globes().clone();
    for to in points {
        let planned = plan(chunks.tracks(), &globes, from, *to).unwrap();
        lay(chunks.tracks_mut(), &globes, &planned).unwrap();
        from = *planned.points.last().unwrap();
    }
}

fn z(z: f32) -> Vec3 {
    Vec3::new(0.5, 64.0, z)
}

fn put(trains: &mut Trains, chunks: &mut ChunkMap, car: &str, at: Vec3) -> VehicleId {
    let blocks = ready_car(car).unwrap();
    trains
        .found(chunks, blocks, at, Vec3::NEG_Z)
        .expect("room on the track")
}

/// A player at the helm of the car `id`, who burns no fuel and pushes the throttle `forward`.
fn driver(chunks: &mut ChunkMap, id: VehicleId, forward: f32) -> Player {
    let vehicle = chunks.vehicles_mut().get_mut(id).unwrap();
    vehicle.controls.forward = forward;
    vehicle.free_fuel = true;
    let helm = cells(vehicle, BlockId::VehicleHelm)[0];
    let mut player = Player::new(1, "Ann".into(), Vec3::ZERO, Transform::default());
    player.deck = Some(Deck {
        vehicle: id,
        position: Vec3::ZERO,
        velocity: Vec3::ZERO,
    });
    player.sitting = Some(Seat {
        at: helm,
        heading: 0.0,
    });
    player
}

fn run(trains: &mut Trains, chunks: &mut ChunkMap, player: Option<&Player>, seconds: f32) {
    for _ in 0..(seconds / STEP) as u32 {
        trains.step(chunks, player.into_iter(), true);
    }
}

fn at(chunks: &ChunkMap, id: VehicleId) -> Vec3 {
    chunks.vehicles().get(id).unwrap().centre_of_mass()
}

/// The bug caught: a car whose file cannot be read, that cannot couple, or a locomotive that
/// nobody can drive, or whose helm looks back.
#[test]
fn every_ready_car_is_whole() {
    for (name, block) in READY_CARS {
        let blocks = ready_car(name).expect(name);
        assert!(is_car(block));
        let car = shared::vehicles::Vehicle::from_blocks(blocks, VehiclePose::default());
        let shape = CarShape::of(&car).expect(name);
        assert!(shape.couplers.iter().all(Option::is_some), "{name}");
        assert!(shape.bogies[0] < shape.bogies[1], "{name}");
        let helms = cells(&car, BlockId::VehicleHelm);
        assert_eq!(helms.len() == 1 && shape.boilers > 0, name == "locomotive");
        assert!(helms.iter().all(|helm| helm_way(&car, *helm) == 1));
    }
}

/// The bug caught: a train that runs off the end of its track, or that stops at the first curve.
#[test]
fn a_train_driven_goes_to_the_end_of_its_track_and_stops_there() {
    let mut chunks = world(&[z(-120.0), Vec3::new(80.0, 64.0, -220.0)]);
    let mut trains = Trains::default();
    let id = put(&mut trains, &mut chunks, "locomotive", z(-20.0));
    let before = at(&chunks, id);
    // nobody drives it
    run(&mut trains, &mut chunks, None, 2.0);
    assert_eq!(at(&chunks, id), before);

    let ann = driver(&mut chunks, id, 1.0);
    run(&mut trains, &mut chunks, Some(&ann), 0.5);
    chunks.vehicles_mut().get_mut(id).unwrap().controls.forward = 0.0;
    run(&mut trains, &mut chunks, Some(&ann), 60.0);
    let train = &trains.trains[0];
    assert_eq!(train.speed, 0.0);
    let end = Vec3::new(80.0, 64.0, -220.0);
    let head = train.route.point(train.head()).at;
    assert!(head.distance(end) < 3.0, "{head}");
    // and its bogies on the track, to which a train of one car is bound
    let vehicle = chunks.vehicles().get(id).unwrap();
    let shape = CarShape::of(vehicle).unwrap();
    for z in shape.bogies {
        let bottom = vehicle.pose.to_world(Vec3::new(shape.x, shape.y, z));
        let (_, _, near) = nearest(chunks.tracks(), chunks.globes(), bottom, 2.0).unwrap();
        assert!(near.at.distance(bottom) < 0.4, "{bottom} {}", near.at);
    }
    // back, the way it came
    chunks.vehicles_mut().get_mut(id).unwrap().controls.forward = -1.0;
    run(&mut trains, &mut chunks, Some(&ann), 1.0);
    chunks.vehicles_mut().get_mut(id).unwrap().controls.forward = 0.0;
    run(&mut trains, &mut chunks, Some(&ann), 5.0);
    assert!(at(&chunks, id).distance(end) > 12.0);
}

/// The bug caught: cars that run through each other, or that cannot be let go.
#[test]
fn cars_that_meet_couple_and_a_coupler_used_lets_them_go() {
    let mut chunks = world(&[z(-200.0), z(-300.0)]);
    let mut trains = Trains::default();
    let coach = put(&mut trains, &mut chunks, "coach", z(-60.0));
    let engine = put(&mut trains, &mut chunks, "locomotive", z(-20.0));
    assert_eq!(trains.trains.len(), 2);
    let ann = driver(&mut chunks, engine, 1.0);
    run(&mut trains, &mut chunks, Some(&ann), 0.2);
    chunks
        .vehicles_mut()
        .get_mut(engine)
        .unwrap()
        .controls
        .forward = 0.0;
    run(&mut trains, &mut chunks, Some(&ann), 15.0);
    assert_eq!(trains.trains.len(), 1);
    assert!(matches!(trains.events[..], [TrainEvent::Coupled(_)]));
    let coupled = at(&chunks, coach).distance(at(&chunks, engine));
    assert!(at(&chunks, coach).z < -65.0);

    // the coupler at the front of the engine: the coach ahead rolls on alone and stops
    let vehicle = chunks.vehicles_mut().get_mut(engine).unwrap();
    let front = cells(vehicle, BlockId::Coupler);
    vehicle.coupler_used = front.into_iter().min_by_key(|cell| cell.z);
    vehicle.controls.rise = 1.0;
    run(&mut trains, &mut chunks, Some(&ann), 0.1);
    assert_eq!(trains.trains.len(), 2);
    run(&mut trains, &mut chunks, Some(&ann), 20.0);
    assert_eq!(trains.trains.len(), 2, "let go, they couple again at once");
    assert!(at(&chunks, coach).distance(at(&chunks, engine)) >= coupled - 0.1);
}

/// The bug caught: a car put behind a train that stands apart from it, or in it.
#[test]
fn a_car_put_behind_a_train_couples_to_it() {
    let mut chunks = world(&[z(-200.0)]);
    let mut trains = Trains::default();
    let engine = put(&mut trains, &mut chunks, "locomotive", z(-100.0));
    let behind = put(&mut trains, &mut chunks, "coach", z(-96.0));
    let last = put(&mut trains, &mut chunks, "freight_car", z(-90.0));
    assert_eq!(trains.trains.len(), 1);
    assert_eq!(trains.trains[0].cars.len(), 3);
    let [a, b, c] = [engine, behind, last].map(|id| at(&chunks, id).z);
    let far = |a: f32, b: f32| (a - b).abs();
    assert!(far(a, b) > 12.0 && far(a, c) > 12.0 && far(b, c) > 12.0);
    // the crate of a car where there is no track, or no room left
    let mut chunks = world(&[z(-18.0)]);
    let mut trains = Trains::default();
    let blocks = || ready_car("coach").unwrap();
    assert!(trains
        .found(&mut chunks, blocks(), z(200.0), Vec3::Z)
        .is_none());
    assert!(trains
        .found(&mut chunks, blocks(), z(-9.0), Vec3::Z)
        .is_some());
    assert!(trains
        .found(&mut chunks, blocks(), z(-9.0), Vec3::Z)
        .is_none());
    assert_eq!(chunks.vehicles().len(), 1);
}

/// The bug caught: a train that takes any curve at any speed, or that jumps off in a world
/// whose rule forbids it.
#[test]
fn a_train_driven_too_fast_into_a_curve_leaves_the_rails_where_the_rule_lets_it() {
    for derailing in [true, false] {
        // a long run, then the tightest curve, and track enough after it not to brake for its end
        let turn = Vec3::new(24.5, 64.0, -624.0);
        let mut chunks = world(&[z(-300.0), z(-600.0), turn, turn + Vec3::X * 300.0]);
        let mut trains = Trains::default();
        let id = put(&mut trains, &mut chunks, "locomotive", z(-20.0));
        let ann = driver(&mut chunks, id, 1.0);
        for _ in 0..(60.0 / STEP) as u32 {
            trains.step(&mut chunks, std::iter::once(&ann), derailing);
        }
        let off = !chunks.vehicles().get(id).unwrap().on_rails;
        assert_eq!(off, derailing);
        assert_eq!(trains.trains.is_empty(), derailing);
    }
}

/// The bug caught: a train that goes through a wall built on its track.
#[test]
fn a_block_on_the_track_stops_a_train_before_it() {
    let mut chunks =
        ChunkMap::with_loaded_region(IVec3::new(-16, 32, -128), IVec3::new(15, 95, 15));
    lay_through(&mut chunks, START, &[z(-120.0)]);
    let wall = IVec3::new(0, 66, -90);
    chunks.set_block(wall, BlockData::new(BlockId::Stone, BlockDirection::Front));
    let mut trains = Trains::default();
    let id = put(&mut trains, &mut chunks, "locomotive", z(-20.0));
    let ann = driver(&mut chunks, id, 1.0);
    run(&mut trains, &mut chunks, Some(&ann), 25.0);
    let train = &trains.trains[0];
    let head = train.route.point(train.head()).at.z;
    assert!((-89.0..-80.0).contains(&head), "{head}");
}

/// The bug caught: the switch a driver chose that the train does not take.
#[test]
fn a_train_takes_the_way_its_driver_chose() {
    for turn in [0.0, 1.0] {
        let mut chunks = world(&[z(-80.0), z(-200.0)]);
        let from = TrackPoint {
            at: z(-80.0),
            ..START
        };
        lay_through(&mut chunks, from, &[Vec3::new(60.0, 64.0, -160.0)]);
        let mut trains = Trains::default();
        let id = put(&mut trains, &mut chunks, "locomotive", z(-20.0));
        let ann = driver(&mut chunks, id, 1.0);
        run(&mut trains, &mut chunks, Some(&ann), 0.2);
        let controls = &mut chunks.vehicles_mut().get_mut(id).unwrap().controls;
        controls.forward = 0.0;
        controls.turn = turn;
        run(&mut trains, &mut chunks, Some(&ann), 45.0);
        let right = aside(START, at(&chunks, id));
        assert_eq!(right > 20.0, turn > 0.0, "{right}");
    }
}

/// The bug caught: a boiler that pulls without fire, or that burns nothing.
#[test]
fn a_boiler_pulls_once_it_has_burnt_some_fuel() {
    let mut chunks = world(&[z(-300.0)]);
    let mut trains = Trains::default();
    let id = put(&mut trains, &mut chunks, "locomotive", z(-20.0));
    let ann = driver(&mut chunks, id, 1.0);
    chunks.vehicles_mut().get_mut(id).unwrap().free_fuel = false;
    let before = at(&chunks, id);
    run(&mut trains, &mut chunks, Some(&ann), 5.0);
    assert!(at(&chunks, id).distance(before) < 0.1);
    chunks.vehicles_mut().get_mut(id).unwrap().fuel = 4000.0;
    run(&mut trains, &mut chunks, Some(&ann), 15.0);
    assert!(at(&chunks, id).distance(before) > 10.0);
    assert!(chunks.vehicles().get(id).unwrap().fuel < 4000.0);
}

/// The bug caught: a train that stands elsewhere, or is no train any more, once its world is
/// left and entered again.
#[test]
fn a_train_loaded_goes_on_as_it_was() {
    let mut chunks = world(&[z(-200.0), Vec3::new(60.0, 64.0, -280.0)]);
    let mut trains = Trains::default();
    put(&mut trains, &mut chunks, "coach", z(-40.0));
    let engine = put(&mut trains, &mut chunks, "locomotive", z(-20.0));
    let ann = driver(&mut chunks, engine, 1.0);
    run(&mut trains, &mut chunks, Some(&ann), 12.0);
    let text = ron::to_string(&trains.to_saved()).unwrap();
    let mut loaded = Trains::load(ron::from_str(&text).unwrap(), &mut chunks);
    let mut twin = trains.clone();
    let mut twin_chunks = chunks.clone();
    assert_eq!(loaded.trains.len(), trains.trains.len());
    run(&mut loaded, &mut chunks, None, 5.0);
    run(&mut twin, &mut twin_chunks, None, 5.0);
    for (a, b) in loaded.trains[0].cars.iter().zip(&twin.trains[0].cars) {
        assert_eq!(a.id, b.id);
        assert!(at(&chunks, a.id).distance(at(&twin_chunks, b.id)) < 0.5);
    }
}

/// The bug caught: a train cut in two, or thrown, at the edge between two sheets of the Earth.
#[test]
fn a_train_runs_whole_over_the_edge_of_a_round_world() {
    let sheets = Sheets::earth();
    let edge = sheets.half() as f32;
    let mut chunks = ChunkMap::default();
    chunks.set_earth(Some(sheets));
    let from = TrackPoint {
        at: Vec3::new(400.5, 70.0, 100.5 - edge),
        along: Vec3::NEG_Z,
    };
    let globes = chunks.globes().clone();
    let planned = plan(chunks.tracks(), &globes, from, from.at - Vec3::Z * 300.0).unwrap();
    lay(chunks.tracks_mut(), &globes, &planned).unwrap();
    let mut trains = Trains::default();
    let start = from.at - Vec3::Z * 40.0;
    let engine = put(&mut trains, &mut chunks, "locomotive", start);
    let coach = put(&mut trains, &mut chunks, "coach", start + Vec3::Z * 6.0);
    assert_eq!(trains.trains.len(), 1);
    let apart = globes.distance(at(&chunks, engine), at(&chunks, coach));
    let ann = driver(&mut chunks, engine, 1.0);
    let mut last = at(&chunks, engine);
    for _ in 0..(40.0 / STEP) as u32 {
        trains.step(&mut chunks, std::iter::once(&ann), true);
        let now = at(&chunks, engine);
        assert!(globes.distance(last, now) < 1.0);
        last = now;
        let gap = globes.distance(globes.point(now), globes.point(at(&chunks, coach)));
        assert!((gap - apart).abs() < 0.2, "{gap} {apart}");
        // as the step of the vehicles does once they moved
        for (_, vehicle) in chunks.vehicles_mut().iter_mut() {
            let at = vehicle.centre_of_mass();
            if let Some(seam) = globes.seam_at(at) {
                vehicle.cross(&seam.crossing(at));
            }
        }
    }
    let crossed = globes.unfolding(start, at(&chunks, engine));
    assert!(crossed.is_some(), "it never came to the edge");
}
