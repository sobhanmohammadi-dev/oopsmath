//! The vehicles on the server (`docs/rfcs/vehicles.md`): their physics, their fuel, the
//! players they run over, how the clients hear of them, their saving and the `/vehicle`
//! command. Their blocks and poses are in `ChunkMap::vehicles` (`shared::vehicles`).

pub mod air;
pub mod broadcast;
pub mod cargo;
pub mod command;
pub mod crash;
#[cfg(test)]
mod crash_tests;
#[cfg(test)]
mod crossing_tests;
pub mod dock;
#[cfg(test)]
mod flight_tests;
pub mod forces;
pub mod gantry;
pub mod heat;
pub mod helm;
pub mod links;
pub mod physics;
pub mod ram;
pub mod save;
pub mod ships;

pub use broadcast::{broadcast_vehicles_system, VehicleViews};
pub use physics::{vehicle_physics_system, VehiclePhysics};
