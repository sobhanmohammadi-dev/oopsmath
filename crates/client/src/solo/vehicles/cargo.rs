//! What the vehicles carry, at each world tick (`shared::vehicles::cargo`): how full and how
//! heavy their containers are, and the items of those that broke.

use std::collections::HashMap;

use bevy::prelude::*;
use shared::players::blocks::BrokenBlock;
use shared::vehicles::{cargo, VehicleId};
use shared::world::BlockId;

use crate::solo::world::data::ServerWorldMap;

/// Weighs the vehicles whose items changed, and drops what the containers broken held.
pub fn cargo_system(
    mut world_map: ResMut<ServerWorldMap>,
    mut seen: Local<HashMap<VehicleId, u64>>,
) {
    let world_map = world_map.as_mut();
    let mut dropped = Vec::new();
    for (id, vehicle) in world_map.chunks.vehicles_mut().iter_mut() {
        let rebuilt = seen.insert(id, vehicle.revision()) != Some(vehicle.revision());
        if vehicle.weigh_cargo() || rebuilt {
            vehicle.stowed = cargo::stowed(vehicle);
        }
        let pose = vehicle.pose;
        dropped.extend(
            vehicle
                .take_spilled()
                .into_iter()
                .map(|(cell, contents)| (pose.to_world(cell.as_vec3() + 0.5), contents)),
        );
    }
    seen.retain(|id, _| world_map.chunks.vehicles().contains(*id));
    for (at, contents) in dropped {
        let broken = BrokenBlock {
            position: at.floor().as_ivec3(),
            block: BlockId::CargoBay,
            contents: Some(contents),
            furnace: None,
            harvested: false,
        };
        world_map
            .dropped_items
            .drop_block_items(&broken, &mut rand::thread_rng());
    }
}
