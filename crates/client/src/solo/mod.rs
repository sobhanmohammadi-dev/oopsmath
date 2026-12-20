//! The single-player simulation: the authoritative world, mobs, blocks and world files.
//!
//! It runs in a thread of the game process and exchanges the game's protocol messages with the
//! client over a loopback socket. It keeps no online services, accounts or mods.

pub mod agent;
pub mod bots;
pub mod clock;
mod content;
pub(crate) mod edges;
pub mod ghosts;
mod init;
pub mod mob;
pub mod mods;
pub mod modules;
mod network;
pub mod perf;
mod photos;
pub mod rules;
mod shutdown;
mod spells;
pub(crate) mod testing;
mod trains;
pub mod vehicles;
pub mod world;
mod world_edit;

pub use clock::ServerClock;
pub use init::{
    acquire_local_ephemeral_udp_socket, acquire_local_socket_pair, acquire_socket_by_port, init,
    init_parked, init_with_options, network_folder, ServerOptions, ServerTime,
};
pub use mob::fireball;
pub use network::join;
pub use shutdown::request_shutdown;
pub use world::chunk_files::{read_chunk, region_file_name, region_of, write_chunk_in_region};
pub use world::data::ServerWorldMap;
pub use world::disasters;
pub use world::explosion;
pub use world::flow::LiquidFlow;
pub use world::format::{write_meta, WorldMeta, FORMAT_VERSION, WORLD_FILE};
pub use world::generation::{generate_chunk, WorldGenerator};
pub use world::power;
