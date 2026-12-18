//! The ships' official module (`docs/rfcs/ship-modules.md`): the messages of the pilots and of
//! the players at a gantry (`shared::vehicles::msg::ShipMsg`), and what docked ships take of
//! their stations.

use std::collections::HashSet;

use bevy::prelude::*;
use bevy_renet::RenetServer;
use shared::features::{ids, FeatureCodec};
use shared::messages::{FeatureMessage, ServerToClientMessage};
use shared::vehicles::aboard::helm_of;
use shared::vehicles::msg::ShipMsg;
use shared::vehicles::stages::{self, Staged};
use shared::vehicles::{VehicleId, MAX_VEHICLES};
use shared::world::ChunkMap;

use super::{command, gantry, links};
use crate::solo::modules::{gate_sets, ServerModule};
use crate::solo::network::dispatcher::FeatureSet;
use crate::solo::network::extensions::SendGameMessageExtension;
use crate::solo::world::data::ServerWorldMap;

/// Spaceflight: its messages. The vehicles themselves need no module.
pub struct ShipsModule;

impl ServerModule for ShipsModule {
    fn id(&self) -> &'static str {
        "space_ships"
    }

    fn depends_on(&self) -> &'static [&'static str] {
        &[]
    }

    fn feature(&self) -> Option<&'static str> {
        Some(ids::SPACE_SHIPS)
    }

    fn sets(&self) -> &'static [FeatureSet] {
        &[]
    }

    fn build(&self, app: &mut App) {
        app.init_resource::<links::Links>();
        gate_sets(app, self.sets(), self.feature());
    }

    fn handle_feature_message(
        &self,
        client_id: u64,
        msg: &FeatureMessage,
        world: &mut World,
    ) -> bool {
        if msg.feature != ShipMsg::FEATURE {
            return false;
        }
        let answer = match ShipMsg::decode(msg) {
            Ok(ShipMsg::Stage) => world
                .get_resource_mut::<ServerWorldMap>()
                .and_then(|mut map| stage(&mut map, client_id))
                .map(ShipMsg::Staged),
            Ok(ShipMsg::OpenGantry { at }) => gantry::open(world, client_id, at),
            Ok(ShipMsg::Build { at, plan, ring }) => {
                gantry::build(world, client_id, at, &plan, ring)
            }
            Ok(ShipMsg::StopBuilding { at }) => gantry::stop(world, client_id, at),
            Ok(
                msg @ (ShipMsg::Couple
                | ShipMsg::Uncouple
                | ShipMsg::OpenLink { .. }
                | ShipMsg::CloseLink
                | ShipMsg::Carry { .. }
                | ShipMsg::StopCarrying
                | ShipMsg::SetFlow { .. }),
            ) => {
                links::asked(world, client_id, &msg);
                None
            }
            Ok(_) => {
                debug!("Client {client_id} sent a ship message only the server sends");
                None
            }
            Err(err) => {
                debug!("Client {client_id}: {err}");
                None
            }
        };
        if let Some(answer) = answer {
            if let Some(mut server) = world.get_resource_mut::<RenetServer>() {
                send(&mut server, client_id, &answer);
            }
        }
        true
    }
}

/// Sends `msg` to the client `client_id`.
pub(super) fn send(server: &mut RenetServer, client_id: u64, msg: &ShipMsg) {
    match msg.encode() {
        Ok(msg) => server.send_game_message(client_id, ServerToClientMessage::Feature(msg)),
        Err(err) => error!("{err}"),
    }
}

/// The key of the stages of the pilot `client_id`: lights the boosters of its ship, or drops a
/// part of it. None for a player at no helm.
fn stage(map: &mut ServerWorldMap, client_id: u64) -> Option<Staged> {
    let player = map.players.get(&client_id).filter(|p| !p.is_dead())?;
    let id = helm_of(player, &map.chunks)?;
    Some(stage_ship(&mut map.chunks, id))
}

/// Lights the boosters of the ship `id`, or drops its next part, which is a vehicle of its own.
pub fn stage_ship(chunks: &mut ChunkMap, id: shared::vehicles::VehicleId) -> Staged {
    let room = MAX_VEHICLES.saturating_sub(chunks.vehicles().len());
    let Some(vehicle) = chunks.vehicles_mut().get_mut(id) else {
        return Staged::Nothing;
    };
    let (staged, cut) = stages::next_stage(vehicle);
    for part in cut.into_iter().take(room) {
        let new = command::new_id(chunks);
        chunks.vehicles_mut().insert(new, part);
    }
    staged
}

/// What the docked ships take of their stations this world tick (`dock::refill`).
/// Their pilots are told when they dock and when they leave.
pub fn refill_docked_system(
    mut world_map: ResMut<ServerWorldMap>,
    mut server: ResMut<RenetServer>,
    mut docked: Local<HashSet<VehicleId>>,
) {
    super::dock::refill(&mut world_map.chunks);
    let now: HashSet<VehicleId> = world_map
        .chunks
        .vehicles()
        .iter()
        .filter(|(_, vehicle)| vehicle.docked.is_some())
        .map(|(id, _)| id)
        .collect();
    if now == *docked {
        return;
    }
    for (client, player) in &world_map.players {
        let Some(id) = helm_of(player, &world_map.chunks) else {
            continue;
        };
        if now.contains(&id) != docked.contains(&id) {
            send(&mut server, *client, &ShipMsg::Docked(now.contains(&id)));
        }
    }
    *docked = now;
}
