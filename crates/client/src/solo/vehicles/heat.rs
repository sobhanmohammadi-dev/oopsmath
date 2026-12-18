//! The heat of the engines of a ship (`docs/rfcs/ship-modules.md`, Breakdowns): its big engines
//! warm it as they push, its hull and its radiators cool it, the faster in the air. Too hot, its
//! engines are held back until it has cooled.

use bevy::math::Vec3;
use shared::vehicles::parts::PartKind;
use shared::vehicles::Vehicle;

/// The heat of an engine at full throttle, in shares of what a ship stands, a second: the ergol
/// cools the ones it burns in, the nuclear one has an atom to cool.
pub fn warmth(kind: PartKind) -> f32 {
    match kind {
        PartKind::MainEngine => 0.0015,
        PartKind::HeavyEngine => 0.004,
        PartKind::IonDrive => 0.004,
        PartKind::NuclearEngine => 0.022,
        _ => 0.0,
    }
}

/// What a hull and a radiator cool in the Void, a second; the air of the ground doubles both.
const HULL_COOLS: f32 = 0.002;
const RADIATOR_COOLS: f32 = 0.018;
/// What the sun warms a hull, a second, where it starts to burn (`Sun::heat`): more than any
/// radiators cool there, and what a pair of them holds at half the way.
pub const SUN_WARMS: f32 = 0.1;
/// How cool a ship must be again for its engines to push whole.
const COOL_AGAIN: f32 = 0.7;
/// The most an engine of a ship too hot is throttled.
pub const HELD_BACK: f32 = 0.3;

/// How many steps the fire of the sun takes to eat a block of a hull where it starts to burn
/// (`Sun::heat` 1), and how many blocks it eats a step on its ground (2).
const A_BLOCK_EVERY: f32 = 40.0;
const VAPORISED: usize = 24;

/// How many blocks of a hull the sun eats at the step `step`, its heat being `heat`.
pub fn eaten(heat: f32, step: u64) -> usize {
    if heat < 1.0 {
        return 0;
    }
    if heat >= 2.0 {
        return VAPORISED;
    }
    let every = A_BLOCK_EVERY * (1.0 - 0.9 * (heat - 1.0));
    usize::from(step.is_multiple_of(every.max(1.0) as u64))
}

/// Burns `count` blocks of `vehicle`, those the most turned `toward` the sun, a way in the map:
/// nothing is left of them.
pub fn scorch(vehicle: &mut Vehicle, toward: Vec3, count: usize) {
    let toward = vehicle.pose.rotation.inverse() * toward;
    for _ in 0..count {
        let facing = |cell: &bevy::math::IVec3| cell.as_vec3().dot(toward);
        let cells = vehicle.blocks().map(|(cell, _)| cell);
        let Some(cell) = cells.max_by(|a, b| facing(a).total_cmp(&facing(b))) else {
            return;
        };
        if !vehicle.set_block(cell, None).unwrap_or(false) {
            return;
        }
    }
}

/// Warms `vehicle` by `warmth`, what its engines gave this step of `seconds`, and cools it by its
/// `radiators` in `air`.
pub fn step(vehicle: &mut Vehicle, warmth: f32, radiators: usize, air: f32, seconds: f32) {
    let cooling = (HULL_COOLS + RADIATOR_COOLS * radiators as f32) * (1.0 + air.clamp(0.0, 1.0));
    vehicle.heat = (vehicle.heat + (warmth - cooling) * seconds).clamp(0.0, 1.0);
    vehicle.overheated = if vehicle.overheated {
        vehicle.heat > COOL_AGAIN
    } else {
        vehicle.heat >= 1.0
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::vehicles::VehiclePose;

    /// How many seconds a ship runs its nuclear engine before it is held back, with `radiators`,
    /// up to ten minutes.
    fn runs(radiators: usize) -> f32 {
        let mut ship = Vehicle::new(VehiclePose::default());
        let mut seconds = 0.0;
        while !ship.overheated && seconds < 600.0 {
            step(
                &mut ship,
                warmth(PartKind::NuclearEngine),
                radiators,
                0.0,
                0.1,
            );
            seconds += 0.1;
        }
        seconds
    }

    #[test]
    fn radiators_let_an_engine_run_longer_and_a_ship_too_hot_cools_before_it_goes_on() {
        assert!(runs(0) < runs(1));
        assert!(runs(2) >= 600.0, "two hold it");
        let mut ship = Vehicle::new(VehiclePose::default());
        (ship.heat, ship.overheated) = (1.0, true);
        step(&mut ship, 0.0, 1, 0.0, 1.0);
        assert!(ship.overheated, "still hot");
        for _ in 0..60 {
            step(&mut ship, 0.0, 1, 0.0, 1.0);
        }
        assert!(!ship.overheated);
    }
}
