//! `/train` (`docs/rfcs/trains.md`): an operator's command that puts a ready car on the track
//! near its author, takes the nearest car away, or lists the trains.

use bevy::math::Vec3;
use shared::players::PLAYER_HEIGHT;
use shared::trains::READY_CARS;

use super::place::{ready_car, step_aside};
use crate::solo::world::data::ServerWorldMap;

/// How far from its author the car `/train remove` takes away may be.
const REACH: f32 = 24.0;

/// What `/train` does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrainCommand {
    /// `/train spawn <car>`
    Spawn(String),
    /// `/train remove`: the nearest car.
    Remove,
    /// `/train list`
    List,
}

/// Reads the words after `/train`.
pub fn parse(words: &[&str]) -> Option<Result<TrainCommand, String>> {
    Some(match words {
        ["spawn", name] if READY_CARS.iter().any(|(car, _)| car == name) => {
            Ok(TrainCommand::Spawn(name.to_string()))
        }
        ["spawn", name] => {
            let names: Vec<&str> = READY_CARS.iter().map(|(name, _)| *name).collect();
            Err(format!(
                "No car is named {name}: there are {}",
                names.join(", ")
            ))
        }
        ["remove"] => Ok(TrainCommand::Remove),
        ["list"] => Ok(TrainCommand::List),
        _ => return None,
    })
}

/// Runs `/train` for the player `author`: its answer.
pub fn run(world_map: &mut ServerWorldMap, author: u64, command: TrainCommand) -> String {
    let Some(player) = world_map.players.get_mut(&author) else {
        return String::new();
    };
    let chunks = &mut world_map.chunks;
    let trains = &mut world_map.trains;
    let feet = player.position - Vec3::Y * PLAYER_HEIGHT / 2.0;
    let look = player.camera_transform.forward().as_vec3();
    match command {
        TrainCommand::Spawn(name) => {
            let Some(blocks) = ready_car(&name) else {
                return format!("The car {name} cannot be read");
            };
            match trains.found(chunks, blocks, feet, look) {
                Some(id) => {
                    step_aside(player, chunks, id);
                    format!("Put a {} on the track", name.replace('_', " "))
                }
                None => "No track near you, or no room on it".to_string(),
            }
        }
        TrainCommand::Remove => {
            let globes = chunks.globes();
            let nearest = chunks
                .vehicles()
                .iter()
                .filter(|(_, vehicle)| vehicle.on_rails)
                .map(|(id, vehicle)| (globes.distance(feet, vehicle.centre_of_mass()), id))
                .filter(|(apart, _)| *apart <= REACH)
                .min_by(|a, b| a.0.total_cmp(&b.0));
            match nearest {
                Some((_, id)) => {
                    trains.take_off(chunks, id);
                    "Removed the nearest car".to_string()
                }
                None => "No car near you".to_string(),
            }
        }
        TrainCommand::List => {
            if trains.trains.is_empty() {
                return "No train in this world".to_string();
            }
            let globes = chunks.globes();
            let lines = trains.trains.iter().filter_map(|train| {
                let head = chunks.vehicles().get(train.cars.first()?.id)?;
                let at = head.centre_of_mass();
                let cars = match train.cars.len() {
                    1 => "1 car".to_string(),
                    count => format!("{count} cars"),
                };
                Some(format!(
                    "{cars} at {:.0} {:.0} {:.0}, {:.0} blocks away, {:.0} blocks/s",
                    at.x,
                    at.y,
                    at.z,
                    globes.distance(at, feet),
                    train.speed
                ))
            });
            lines.collect::<Vec<_>>().join("\n")
        }
    }
}
