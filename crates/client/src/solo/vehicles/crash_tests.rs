//! Tests of the crashes (`crash`), through the physics.

use bevy::math::{IVec3, Quat, Vec3};
use shared::players::game_mode::MAX_HEALTH;
use shared::players::sitting::Seat;
use shared::players::Player;
use shared::vehicles::aboard::{helm_of, Deck};
use shared::vehicles::blueprint::Blueprint;
use shared::vehicles::crash::SAFE;
use shared::vehicles::parts::PartKind;
use shared::vehicles::{ergol, modules, Vehicle, VehicleId, VehiclePose, MAX_VEHICLES};
use shared::world::{BlockData, BlockDirection, BlockId, ChunkMap};

use super::command::PREFABS;
use super::crash::{shake_crew, Crash};
use super::physics::{settle_crash, step, VehiclePhysics};
use crate::solo::world::data::ServerWorldMap;
use shared::vehicles::{flight::is_ship, Alarm};
use shared::world::WorldRules;

const SHIP: VehicleId = VehicleId(1);

/// A plain of stone whose top is at 0.
fn plain() -> ChunkMap {
    let mut chunks =
        ChunkMap::with_loaded_region(IVec3::new(-96, -32, -96), IVec3::new(95, 95, 95));
    let (lo, hi) = (IVec3::new(-90, -20, -90), IVec3::new(90, -1, 90));
    chunks.fill_box(lo, hi, BlockId::Stone);
    chunks.take_changed_blocks();
    chunks
}

fn prefab(name: &str) -> Vehicle {
    let (_, text) = PREFABS.iter().find(|(known, _)| *known == name).unwrap();
    let blocks = Blueprint::parse(text).unwrap().blocks().unwrap();
    let mut ship = Vehicle::from_blocks(blocks, VehiclePose::default());
    ship.set_ergol(ergol::capacity(&ship));
    ship
}

/// Puts `ship`, turned by `rotation`, a little above the plain, going down at `speed`.
fn falling(chunks: &mut ChunkMap, mut ship: Vehicle, rotation: Quat, speed: f32) {
    ship.pose.rotation = rotation;
    let (lo, hi) = ship.world_box().unwrap();
    let middle = (lo + hi) / 2.0;
    ship.pose.translation -= Vec3::new(middle.x, lo.y - 1.5, middle.z);
    ship.velocity = Vec3::NEG_Y * speed;
    chunks.vehicles_mut().insert(SHIP, ship);
}

fn run(chunks: &mut ChunkMap, steps: u64) -> Vec<Crash> {
    let mut physics = VehiclePhysics::default();
    (0..steps)
        .flat_map(|tick| step(&mut physics, chunks, tick))
        .collect()
}

fn left(chunks: &ChunkMap) -> usize {
    chunks.vehicles().get(SHIP).map_or(0, Vehicle::len)
}

/// The bugs caught: a ship that survives a fall at full speed, whichever way it is turned, or one
/// that a rough landing breaks.
#[test]
fn a_ship_comes_apart_at_full_speed_and_stands_a_rough_landing() {
    for name in ["sparrow", "kestrel", "condor"] {
        for turn in [0.0, -0.5, -1.5] {
            let whole = prefab(name).len();
            let mut chunks = plain();
            falling(
                &mut chunks,
                prefab(name),
                Quat::from_rotation_x(turn),
                SAFE * 0.6,
            );
            run(&mut chunks, 30);
            assert_eq!(left(&chunks), whole, "{name} turned by {turn}, landing");

            let mut chunks = plain();
            let fastest = shared::vehicles::MAX_VEHICLE_SPEED;
            falling(
                &mut chunks,
                prefab(name),
                Quat::from_rotation_x(turn),
                fastest,
            );
            let crashes = run(&mut chunks, 60);
            let kept = left(&chunks);
            assert!(
                kept < whole / 2,
                "{name} turned by {turn}: {kept} of {whole}"
            );
            assert!(chunks.vehicles().len() > 1, "{name}: its parts lie about");
            assert!(chunks.vehicles().len() <= MAX_VEHICLES);
            for (_, part) in chunks.vehicles().iter() {
                for (core, of) in modules::cores(part.blocks()) {
                    let cells = modules::Module::of(of.id).unwrap().cells_at(core, &of);
                    let whole = cells.iter().all(|cell| part.block(*cell).is_some());
                    assert!(whole, "{name}: half a {:?} cannot be taken back", of.id);
                }
            }
            assert!(crashes.iter().any(|crash| crash.blast.is_some()), "{name}");
            let shock = crashes.iter().map(|c| c.shock).fold(0.0, f32::max);
            assert!(shock <= fastest * 1.05, "{name}: no harder than it went");
        }
    }
}

/// The bug caught: a shock that takes a module off before any broke down.
#[test]
fn a_middling_shock_breaks_modules_down_before_any_comes_off() {
    let mut first_fault = None;
    let mut first_off = None;
    for speed in 8..50 {
        let mut chunks = plain();
        let ship = prefab("kestrel");
        let whole = ship.len();
        falling(&mut chunks, ship, Quat::IDENTITY, speed as f32);
        run(&mut chunks, 12);
        let ship = chunks.vehicles().get(SHIP).unwrap();
        let faulty = ship.blocks().any(|(_, block)| modules::is_faulty(&block));
        if faulty {
            first_fault.get_or_insert(speed);
        }
        if ship.len() < whole {
            first_off.get_or_insert(speed);
            break;
        }
    }
    assert!(first_fault.unwrap() < first_off.unwrap());
}

/// The bug caught: a pilot left in a ship that is no longer the one it flies, or aboard nothing,
/// and one who walks away from the fastest crash.
#[test]
fn a_pilot_stays_in_its_cockpit_and_is_hurt_the_harder_the_faster() {
    let hurt = |speed: f32| {
        let mut chunks = plain();
        let ship = prefab("kestrel");
        let seat = ship
            .blocks()
            .find(|(_, block)| PartKind::of(block.id) == Some(PartKind::Helm))
            .unwrap();
        falling(&mut chunks, ship, Quat::IDENTITY, speed);
        let mut pilot = Player {
            sitting: Some(Seat {
                at: seat.0,
                heading: 0.0,
            }),
            deck: Some(Deck {
                vehicle: SHIP,
                position: seat.0.as_vec3() + 0.5,
                velocity: Vec3::ZERO,
            }),
            ..Default::default()
        };
        let mut physics = VehiclePhysics::default();
        for tick in 0..30 {
            for crash in step(&mut physics, &mut chunks, tick) {
                shake_crew(&chunks, &crash, std::iter::once(&mut pilot));
            }
        }
        assert_eq!(helm_of(&pilot, &chunks), Some(SHIP), "at {speed}");
        MAX_HEALTH - pilot.health
    };
    assert_eq!(hurt(SAFE * 0.8), 0);
    let middling = hurt(30.0);
    assert!(middling > 0 && middling < MAX_HEALTH, "{middling}");
    assert_eq!(hurt(shared::vehicles::MAX_VEHICLE_SPEED), MAX_HEALTH);
}

/// The bug caught: one of two ships that meet head on taking all of the shock, or none.
#[test]
fn two_vehicles_that_meet_share_the_shock_and_the_lighter_takes_more() {
    let cube = |size: i32, at: Vec3, velocity: Vec3| {
        let cells =
            (0..size).flat_map(|x| (0..size).flat_map(move |y| (0..size).map(move |z| (x, y, z))));
        let block = BlockData::new(BlockId::IronBlock, BlockDirection::Front);
        let mut cube = Vehicle::from_blocks(
            cells.map(|(x, y, z)| (IVec3::new(x, y, z), block)),
            VehiclePose::at(at),
        );
        cube.velocity = velocity;
        cube
    };
    let shocks = |sizes: [i32; 2]| {
        let mut chunks = plain();
        let vehicles = chunks.vehicles_mut();
        vehicles.insert(
            SHIP,
            cube(sizes[0], Vec3::new(-6.0, 50.0, 0.0), Vec3::X * 15.0),
        );
        vehicles.insert(
            VehicleId(2),
            cube(sizes[1], Vec3::new(3.0, 50.0, 0.0), Vec3::NEG_X * 15.0),
        );
        let crashes = run(&mut chunks, 40);
        [SHIP, VehicleId(2)].map(|id| {
            let own = crashes.iter().filter(|crash| crash.vehicle == id);
            own.map(|crash| crash.shock).fold(0.0, f32::max)
        })
    };
    let [a, b] = shocks([3, 3]);
    assert!(a > 10.0 && (a - b).abs() < 1.0, "{a} {b}");
    let [heavy, light] = shocks([4, 2]);
    assert!(light > heavy, "{light} {heavy}");
    let [_, plate] = shocks([8, 1]);
    assert!(plate <= 32.0, "no harder than they met: {plate}");
}

/// The bug caught: a ship at the bottom of its landing that its legs do not save.
#[test]
fn landing_legs_take_some_of_the_shock() {
    let shock = |legs: bool| {
        let mut chunks = plain();
        let core = BlockData::new(BlockId::VehicleCore, BlockDirection::Front);
        let iron = BlockData::new(BlockId::IronBlock, BlockDirection::Front);
        let gear = shared::vehicles::parts::facing_block(BlockId::LandingGear, IVec3::NEG_Y);
        let mut blocks = vec![(IVec3::Y, core)];
        for (x, z) in [
            (-1, -1),
            (-1, 1),
            (1, -1),
            (1, 1),
            (0, 1),
            (0, -1),
            (1, 0),
            (-1, 0),
        ] {
            blocks.push((IVec3::new(x, 1, z), iron));
            blocks.push((IVec3::new(x, 0, z), if legs { gear } else { iron }));
        }
        let ship = Vehicle::from_blocks(blocks, VehiclePose::default());
        falling(&mut chunks, ship, Quat::IDENTITY, 18.0);
        let crashes = run(&mut chunks, 20);
        crashes.iter().map(|crash| crash.shock).fold(0.0, f32::max)
    };
    assert!(shock(true) < shock(false) - 4.0);
}

/// The bug caught: a boat, a plane or a car that the crashes of the ships forget, or that breaks
/// at the first bump.
#[test]
fn what_is_no_ship_breaks_in_a_crash_and_not_at_a_bump_too() {
    let mut seen = 0;
    for (name, _) in PREFABS {
        if is_ship(&prefab(name)) || prefab(name).anchored {
            continue;
        }
        seen += 1;
        let whole = prefab(name).len();
        for (speed, breaks) in [(SAFE * 0.5, false), (50.0, true)] {
            let mut chunks = plain();
            falling(&mut chunks, prefab(name), Quat::IDENTITY, speed);
            run(&mut chunks, 30);
            assert_eq!(left(&chunks) < whole, breaks, "{name} at {speed}");
        }
    }
    assert!(seen > 0);
}

/// The bugs caught: a crash that digs where the rule keeps the blocks, and a crew killed by the
/// blast of its own ship after a crash it survived.
#[test]
fn a_crash_digs_by_the_rule_of_the_world_and_its_blast_spares_its_crew() {
    let crash = |breaking: bool, shock: f32, blast: Option<f32>| {
        let mut map = ServerWorldMap {
            chunks: plain(),
            ..Default::default()
        };
        map.chunks.vehicles_mut().insert(SHIP, prefab("kestrel"));
        let pilot = Player {
            id: 1,
            position: Vec3::Y,
            deck: Some(Deck {
                vehicle: SHIP,
                position: Vec3::ONE,
                velocity: Vec3::ZERO,
            }),
            ..Default::default()
        };
        map.players.insert(1, pilot);
        let rules = WorldRules {
            blast_breaking: breaking,
            ..Default::default()
        };
        let crash = Crash {
            vehicle: SHIP,
            at: Vec3::new(0.5, 0.0, 0.5),
            shock,
            blast,
            pieces: Vec::new(),
            lost: Vec::new(),
        };
        settle_crash(&mut map, &rules, &crash);
        let dug = map.chunks.get_block(IVec3::new(0, -1, 0)).is_none();
        (dug, MAX_HEALTH - map.players[&1].health)
    };
    assert!(crash(true, 55.0, None).0);
    assert!(!crash(false, 55.0, None).0);
    assert!(!crash(true, SAFE, None).0, "a bump digs nothing");
    let (dug, hurt) = crash(true, 25.0, Some(5.0));
    assert!(dug);
    assert_eq!(hurt, crash(true, 25.0, None).1);
}

/// The bug caught: an alarm that rings at each landing, or only once it is too late.
#[test]
fn the_alarm_says_to_brake_before_it_says_it_is_too_late() {
    let alarms = |height: f32, speed: f32| {
        let mut chunks = plain();
        falling(&mut chunks, prefab("kestrel"), Quat::IDENTITY, speed);
        let ship = chunks.vehicles_mut().get_mut(SHIP).unwrap();
        ship.pose.translation.y += height;
        let mut physics = VehiclePhysics::default();
        let mut heard = Vec::new();
        for tick in 0..90 {
            let crashed = !step(&mut physics, &mut chunks, tick).is_empty();
            let alarm = chunks.vehicles().get(SHIP).unwrap().alarm;
            if crashed {
                break;
            }
            if alarm != Alarm::None && heard.last() != Some(&alarm) {
                heard.push(alarm);
            }
        }
        heard
    };
    assert_eq!(alarms(0.0, SAFE * 0.3), []);
    assert_eq!(alarms(60.0, 45.0), [Alarm::Brake, Alarm::Impact]);
}
