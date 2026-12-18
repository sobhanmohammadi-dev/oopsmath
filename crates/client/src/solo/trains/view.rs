//! What the clients are told of the trains: all of them when one changes, at the world rate
//! (`TrainMsg::All`), and what the players near hear and read of what happened to one
//! (`TrainEvent`).

use bevy::prelude::*;
use bevy_renet::RenetServer;
use shared::features::FeatureCodec;
use shared::messages::ServerToClientMessage;
use shared::trains::{TrainMsg, TrainView};

use super::{Train, TrainEvent, Trains};
use crate::solo::network::extensions::SendGameMessageExtension;
use crate::solo::world::data::ServerWorldMap;

/// How far what happens to a train is heard, in blocks.
const HEARD: f32 = 48.0;
/// The pressure is told by steps of this many hundredths.
const PRESSURE_STEP: f32 = 5.0;

impl Train {
    fn view(&self, chunks: &shared::world::ChunkMap) -> TrainView {
        let boilers = self.cars.iter().filter(|car| car.shape.boilers > 0);
        let (count, full) = boilers.clone().fold((0, 0.0), |(count, full), car| {
            (count + 1, full + car.pressure)
        });
        let pressure = full / (count as f32).max(1.0) * 100.0;
        TrainView {
            cars: self.cars.iter().map(|car| (car.id, car.ahead)).collect(),
            notch: self.notch,
            limit: self.limit.map(|limit| limit as u8),
            pressure: ((pressure / PRESSURE_STEP).ceil() * PRESSURE_STEP) as u8,
            fired: boilers.clone().any(|car| {
                let vehicle = chunks.vehicles().get(car.id);
                self.free || vehicle.is_some_and(|vehicle| vehicle.fuel > 0.0)
            }),
            switch: self.switch,
            braking: self.braking && self.speed > 0.0,
            whistling: self.whistling,
        }
    }
}

impl Trains {
    pub fn views(&self, chunks: &shared::world::ChunkMap) -> Vec<TrainView> {
        self.trains.iter().map(|train| train.view(chunks)).collect()
    }
}

/// The message that tells a client of every train.
pub fn all_trains(views: Vec<TrainView>) -> Option<ServerToClientMessage> {
    match TrainMsg::All(views).encode() {
        Ok(msg) => Some(ServerToClientMessage::Feature(msg)),
        Err(err) => {
            error!("{err}");
            None
        }
    }
}

/// Tells the players in the world of the trains that changed, and of what happened to them.
pub fn broadcast_trains_system(
    mut server: ResMut<RenetServer>,
    mut world_map: ResMut<ServerWorldMap>,
    mut told: Local<Vec<TrainView>>,
) {
    let world_map = &mut *world_map;
    let events = std::mem::take(&mut world_map.trains.events);
    for event in events {
        let (at, text, sound) = match event {
            TrainEvent::NoRoom(player) => {
                let text = "hud.train.no_room".to_string();
                server.send_game_message(player, ServerToClientMessage::ModActionBar { text });
                continue;
            }
            TrainEvent::Coupled(at) => (at, "hud.train.coupled", "train/couple"),
            TrainEvent::Uncoupled(at) => (at, "hud.train.uncoupled", "train/uncouple"),
            TrainEvent::Derailed(at) => (at, "hud.train.derailed", "train/derail"),
        };
        for client in server.clients_id() {
            let near = world_map.players.get(&client).is_some_and(|player| {
                world_map.chunks.globes().distance(player.position, at) <= HEARD
            });
            if !near {
                continue;
            }
            server.send_game_message(
                client,
                ServerToClientMessage::ModActionBar { text: text.into() },
            );
            let sound = ServerToClientMessage::ModSound {
                name: sound.into(),
                at,
                volume: 1.0,
            };
            server.send_game_message(client, sound);
        }
    }
    let views = world_map.trains.views(&world_map.chunks);
    if views == *told {
        return;
    }
    told.clone_from(&views);
    let Some(message) = all_trains(views) else {
        return;
    };
    for client in server.clients_id() {
        if world_map.players.contains_key(&client) {
            server.send_game_message(client, message.clone());
        }
    }
}
