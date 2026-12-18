//! The single-player simulation runs in a thread of the game's process. The client calls it
//! through this small facade; the simulation lives in `crate::solo`.

use std::net::UdpSocket;

use shared::perf::server::{ServerPerf, ServerThreads, SlowLoop, SlowTick};
use shared::{GameFolderPaths, GameServerConfig, ServerPark};

/// Runs the solo simulation on `socket` until it stops.
pub fn run(
    socket: UdpSocket,
    config: GameServerConfig,
    paths: GameFolderPaths,
) -> Result<(), String> {
    crate::solo::init(socket, config, paths)
}

/// Runs a solo simulation prepared before its player chose to play (`ServerPark`).
pub fn run_parked(
    socket: UdpSocket,
    config: GameServerConfig,
    paths: GameFolderPaths,
    park: ServerPark,
) -> Result<(), String> {
    crate::solo::init_parked(socket, config, paths, park)
}

/// What the simulation measured since the last call.
pub fn take_perf() -> ServerPerf {
    crate::solo::perf::take()
}

/// Its slow ticks and loops not taken yet.
pub fn pending_slow_samples() -> (Vec<SlowTick>, Vec<SlowLoop>) {
    crate::solo::perf::pending_slow_samples()
}

/// The threads of its pools.
pub fn threads() -> ServerThreads {
    crate::solo::perf::threads()
}
