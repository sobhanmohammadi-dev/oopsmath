use crate::solo::{
    clock::{add_clock, ServerClock},
    content::{content_folder, ContentFiles},
    mods::{ModLimits, Mods},
    network::{
        cleanup::cleanup_all_players_from_world,
        dispatcher::{self, setup_resources_and_events},
        join::ServerKey,
        permissions::Permissions,
        transfer::PendingTransfers,
    },
    world::{
        block_numbers::SavedNumbers,
        container_files::insert_with_contents,
        data::{world_dir, ServerWorldMap},
        dropped_items::DroppedItems,
        generation::{spawn_position, WorldGeneration},
        load_from_file::{new_world_data, open_world},
        old_ball, old_islets,
        save::Autosave,
        simulation::{load_generator, LoadedGenerator},
        weather::ServerWeather,
        writer::WorldWriter,
    },
};
use bevy::ecs::schedule::SingleThreadedExecutor;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy_app::ScheduleRunnerPlugin;
use bevy_renet::netcode::{NetcodeServerPlugin, ServerAuthentication, ServerConfig};
use bevy_renet::{netcode::NetcodeServerTransport, RenetServer, RenetServerPlugin};
use rustcraft_protocol::api::NetcodeConfig;
use serde::{Deserialize, Serialize};
use shared::{
    get_shared_renet_config,
    messages::PlayerId,
    status::status_port,
    world::{Biomes, ChunkMap, WorldSeed},
    GameFolderPaths, GameServerConfig, ModSource, NewWorldSettings, ServerAuth, ServerPark,
    REALTIME_TICK, WORLD_TICK_RATIO,
};
use std::fmt::Debug;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::{atomic::AtomicU32, Arc};
use std::time::{Duration, SystemTime};

use std::net::{SocketAddr, UdpSocket};

/// The clock of the world, in world ticks (`TICKS_PER_SECOND`, 20 a second): the day and the
/// night, the growth, and every `*_TICKS` duration count it. Saved with the world, and set by
/// `/time set` and a night slept through, it may jump either way.
#[derive(Resource, Serialize, Deserialize, Debug, Clone)]
pub struct ServerTime(pub u64);

/// The count of the real-time ticks (`REALTIME_TICKS_PER_SECOND`, 60 a second) the server ran
/// since it started: one more at each, never set back nor ahead (`/time set` and a sleep move
/// `ServerTime` only). The snapshots of the players, the boxes their blows are judged against
/// (`mob::rewind`) and the clocks the clients draw the others by count it. A world tick is a
/// real-time tick whose count is a multiple of `WORLD_TICK_RATIO` (`is_world_tick`).
#[derive(Resource, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RealtimeTick(pub u64);

impl RealtimeTick {
    /// Whether this real-time tick is also a world tick: one in `WORLD_TICK_RATIO`, the first
    /// one included.
    pub fn is_world_tick(self) -> bool {
        self.0.is_multiple_of(WORLD_TICK_RATIO)
    }
}

#[derive(Debug)]
pub struct LobbyPlayer {
    pub name: String,
    /// The account of the player on the hub, for a server in hub mode.
    pub account: Option<uuid::Uuid>,
    /// The id of the certificate it joined with, dismissed once the hub revokes it.
    pub certificate: Option<uuid::Uuid>,
}

impl LobbyPlayer {
    pub fn new(name: String) -> Self {
        Self {
            name,
            account: None,
            certificate: None,
        }
    }
}

/// The authenticated clients. A client is added here by its authentication, together with its
/// `Player` in `ServerWorldMap::players`, and both are removed when it disconnects; a client
/// that is connected but absent from the lobby may only ask to authenticate.
#[derive(Debug, Default, Resource)]
pub struct ServerLobby {
    pub players: HashMap<PlayerId, LobbyPlayer>,
}

pub fn acquire_local_ephemeral_udp_socket(ip: IpAddr) -> std::io::Result<UdpSocket> {
    acquire_socket_by_port(ip, 0)
}

pub fn acquire_socket_by_port(ip: IpAddr, port: u16) -> std::io::Result<UdpSocket> {
    UdpSocket::bind(SocketAddr::new(ip, port))
}

/// A game socket on an ephemeral port of `ip` and its status socket on the next port; retries
/// up to 16 times when that port cannot be bound.
pub fn acquire_local_socket_pair(ip: IpAddr) -> std::io::Result<(UdpSocket, UdpSocket)> {
    const ATTEMPTS: usize = 16;
    let mut last_error = None;
    for _ in 0..ATTEMPTS {
        let game = acquire_local_ephemeral_udp_socket(ip)?;
        // The last port has no neighbour: draw another one
        let Some(port) = status_port(game.local_addr()?.port()) else {
            continue;
        };
        match acquire_socket_by_port(ip, port) {
            Ok(status) => return Ok((game, status)),
            Err(err) => last_error = Some(err),
        }
    }
    Err(last_error.unwrap_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::AddrInUse,
            "no ephemeral UDP port had a free port next to it",
        )
    }))
}

/// The period of the loop of the server: the transport sends and receives on every turn, and a
/// tick runs (`FixedUpdate`) on the turns its time has come. A connection takes several round
/// trips: at the tick rate, each would wait up to a tick.
const LOOP_PERIOD: Duration = Duration::from_millis(4);

/// The authenticated transport of a server of the official network, from the `netcode` of its
/// realm's config: its private key, and the addresses the hub's connect tokens name beside the
/// address of its socket. `None` for any other server.
fn secure_transport(
    netcode: Option<&NetcodeConfig>,
    address: std::net::SocketAddr,
) -> Result<Option<(ServerAuthentication, Vec<std::net::SocketAddr>)>, String> {
    let Some(netcode) = netcode else {
        return Ok(None);
    };
    let private_key = rustcraft_protocol::identity::key_from_hex(&netcode.private_key)
        .ok_or("The hub gave a netcode key that is not 32 bytes of hex")?;
    let mut addresses = vec![address];
    for text in &netcode.addresses {
        let public = text
            .parse()
            .map_err(|_| format!("The hub gave a netcode address that is not one: {text:?}"))?;
        if !addresses.contains(&public) {
            addresses.push(public);
        }
    }
    // netcode answers at 32 addresses at most
    addresses.truncate(32);
    Ok(Some((
        ServerAuthentication::Secure { private_key },
        addresses,
    )))
}

fn add_netcode_network(
    app: &mut App,
    socket: UdpSocket,
    max_clients: usize,
    netcode: Option<&NetcodeConfig>,
) -> Result<(), String> {
    app.add_plugins(NetcodeServerPlugin);

    let address = socket
        .local_addr()
        .map_err(|err| format!("The server socket has no local address: {err}"))?;
    info!("Starting server on {address}");

    let (authentication, public_addresses) = match secure_transport(netcode, address)? {
        Some((authentication, addresses)) => {
            info!(
                "Authenticated transport: only the connect tokens of the hub for {addresses:?} let a player in"
            );
            // its players leave only where the hub placed them, with their tokens
            app.insert_resource(PendingTransfers::with_tokens());
            (authentication, addresses)
        }
        // Nothing proves who a client is: it announces its own id. Fine among friends, not
        // for a server open to anyone, which runs with `--auth hub`.
        None => (ServerAuthentication::Unsecure, vec![address]),
    };
    let server_config = ServerConfig {
        current_time: SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default(),
        max_clients,
        protocol_id: shared::PROTOCOL_HASH,
        public_addresses,
        authentication,
    };
    shared::enlarge_socket_buffers(&socket);
    let transport = NetcodeServerTransport::new(server_config, socket)
        .map_err(|err| format!("Could not start the network transport: {err}"))?;

    app.insert_resource(RenetServer::new(get_shared_renet_config()));
    app.insert_resource(transport);
    Ok(())
}

/// The longest time one turn of the loop of a server catches up on: past it, the ticks of a
/// stall are dropped rather than run back to back. 300 ms, 18 real-time ticks: a stall of the
/// machine of a few hundred milliseconds (a save, a burst of chunks) is caught up whole, so that
/// the queues of the clients' inputs and their clocks see no gap, while a server that cannot
/// keep up at all does not spiral into longer and longer turns.
pub(crate) const MAX_CATCH_UP: Duration = Duration::from_millis(300);

/// A tick is one run of the fixed-step systems (`FixedUpdate`): a real-time tick,
/// `REALTIME_TICKS_PER_SECOND` times a second with its duration as delta, instead of at Bevy's
/// default 64 Hz; one in `WORLD_TICK_RATIO` is also a world tick (`RealtimeTick`).
fn set_fixed_timestep(app: &mut App) {
    app.insert_resource(Time::<Fixed>::from_duration(REALTIME_TICK));
    let mut virtual_time = Time::<Virtual>::default();
    virtual_time.set_max_delta(MAX_CATCH_UP);
    app.insert_resource(virtual_time);
}

/// What a server runs beyond its config, for the official network: its network packs and
/// whether it writes anything. A resource of the server.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerOptions {
    /// The packs of `network/` of the data folder whose mods run beside those of the packs of
    /// the content (`--network-pack`), by name and folder.
    pub network_packs: Vec<(String, PathBuf)>,
    /// Nothing is written (`--ephemeral`): neither the world, nor its players, nor the states of
    /// the mods; a world saved under its name is not read, and a player joins with nothing.
    pub ephemeral: bool,
    /// With a realm, the server sends its measures to the hub each minute (`perf::telemetry`):
    /// the `server` binary turns it on unless `RUSTCRAFT_TELEMETRY=0`.
    pub telemetry: bool,
    /// The clock the server ticks on: the time of the machine, unless a test holds it.
    pub clock: ServerClock,
    /// A game of the bench (`crate::solo::bench`), whose hub is the bench's: a player joining offline
    /// is given the account of its name, and the kit of the mini-games lets one start alone.
    pub bench: bool,
    /// A new player spawns at the rim of the well the worldgen mods dug around this place of a
    /// mod (`/locate <place>`), looking into it: the bench's world of a content pack
    /// (`bench::spawn_at_rim`).
    pub spawn_at_rim: Option<String>,
    /// The world is the showground of the vehicles of the bench (`vehicles::showground`): its
    /// plateau, its vehicles, their signs and its train are put at its spawn as it starts, and a
    /// new player spawns before them.
    pub vehicle_showground: bool,
    /// A solo server started before its player chose to play (`shared::ServerPark`): once
    /// loaded, it waits to be claimed before writing anything or ticking, and stops if it is
    /// discarded instead.
    pub park: Option<ServerPark>,
    /// On the official network, the mods run the habitants
    /// (`docs/reference/architecture/habitants.md`) as if the hub allowed them until it answers,
    /// and while it cannot be reached before: the `server` binary and the bench turn it on. Off, as
    /// by default, they run only once the hub's answer allows them: the servers of the tests see
    /// none unless they ask for them.
    pub habitants: bool,
    /// The world builder: Ctrl+S also exports the world as a static template RON.
    pub world_builder: bool,
}

/// The folder of the network packs of the data folder of `paths`: `network/` beside the
/// `content/` the server reads (`content_folder`), or the games of the source tree
/// (`shared::paths::network_folder`).
pub fn network_folder(paths: &GameFolderPaths) -> Option<PathBuf> {
    Some(shared::paths::network_folder(
        content_folder(paths)?.parent()?.parent()?,
    ))
}

impl ServerOptions {
    /// The folders of the network packs `names` in the data folder of `paths`. Fails on a pack
    /// that is not there, or has neither mod built.
    pub fn network_packs(
        paths: &GameFolderPaths,
        names: &[String],
    ) -> Result<Vec<(String, PathBuf)>, String> {
        if names.is_empty() {
            return Ok(Vec::new());
        }
        let folder = network_folder(paths).ok_or("the data folder has no content/")?;
        let mut packs = Vec::new();
        for name in names {
            let dir = folder.join(name);
            if !dir.is_dir() {
                return Err(format!(
                    "There is no network pack {name}: {} is not a folder",
                    dir.display()
                ));
            }
            if !dir.join("gameplay.wasm").is_file() && !dir.join("worldgen.wasm").is_file() {
                return Err(format!(
                    "The network pack {name} is not built: run just build-mods {name}"
                ));
            }
            if !packs.iter().any(|(known, _)| known == name) {
                packs.push((name.clone(), dir));
            }
        }
        Ok(packs)
    }
}

/// Runs the server until it exits. Fails without starting when the saved world cannot be
/// loaded: a fresh world generated over it would destroy the save.
///
/// Installs no logger: the caller owns that, as the server may be embedded in a process that
/// already has one.
pub fn init(
    socket: UdpSocket,
    config: GameServerConfig,
    game_folder_paths: GameFolderPaths,
) -> Result<(), String> {
    run(socket, None, config, game_folder_paths)
}

/// Like `init`, and answers status requests on `status` while the server runs.
pub fn init_with_status(
    socket: UdpSocket,
    status: UdpSocket,
    config: GameServerConfig,
    game_folder_paths: GameFolderPaths,
) -> Result<(), String> {
    run(socket, Some(status), config, game_folder_paths)
}

/// Like `init`, for a solo world prepared while its player is in the menus (`ServerPark`): the
/// server loads the world, its mods and its generation, then waits to be claimed before it
/// writes anything or ticks, and returns without writing if it is discarded instead.
pub fn init_parked(
    socket: UdpSocket,
    config: GameServerConfig,
    game_folder_paths: GameFolderPaths,
    park: ServerPark,
) -> Result<(), String> {
    run_with(
        socket,
        None,
        config,
        game_folder_paths,
        ServerOptions {
            park: Some(park),
            ..default()
        },
    )
}

/// Like `init_with_status` (`status` may be none), with the `options` of a solo world.
pub fn init_with_options(
    socket: UdpSocket,
    status: Option<UdpSocket>,
    config: GameServerConfig,
    game_folder_paths: GameFolderPaths,
    options: ServerOptions,
) -> Result<(), String> {
    run_with(socket, status, config, game_folder_paths, options)
}

fn run(
    socket: UdpSocket,
    status: Option<UdpSocket>,
    config: GameServerConfig,
    game_folder_paths: GameFolderPaths,
) -> Result<(), String> {
    run_with(
        socket,
        status,
        config,
        game_folder_paths,
        ServerOptions::default(),
    )
}

fn run_with(
    socket: UdpSocket,
    status: Option<UdpSocket>,
    config: GameServerConfig,
    game_folder_paths: GameFolderPaths,
    options: ServerOptions,
) -> Result<(), String> {
    let mut options = options;
    let ephemeral = options.ephemeral;
    let mut app = App::new();
    app.add_plugins(MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(LOOP_PERIOD)));
    set_fixed_timestep(&mut app);
    add_clock(&mut app, options.clock.clone());

    app.add_plugins(RenetServerPlugin);

    app.insert_resource(ServerLobby::default());
    app.insert_resource(game_folder_paths.clone());

    let world_name = config.world_name.clone();
    let world_builder = world_name == shared::world::meta::WORLD_BUILDER_WORLD;
    options.world_builder = world_builder;
    // Every path of the world is built from this name: refuse one that is not a plain folder name
    let world_dir = world_dir(&game_folder_paths, &world_name)?;
    let saves = config.saves.clone();
    let is_solo = config.is_solo;
    // before the first chunk is asked for: the pools are made once, at their first use
    crate::solo::world::pool::set_integrated(is_solo);
    let max_players = config.max_players;
    let max_render_distance = config.max_render_distance;
    let new_world = config.new_world.clone();
    let config_auth = config.auth.clone();
    let content_source = config.content;
    let mods_source = config.mods.clone();

    app.insert_resource(config);

    add_netcode_network(&mut app, socket, max_players, None)?;

    setup_resources_and_events(&mut app);

    // Only the players of a hub sign it: an offline server keeps the random key it starts with,
    // and so does a server that writes nothing
    if matches!(config_auth, ServerAuth::Hub(_)) && !ephemeral {
        app.insert_resource(ServerKey::load_or_create(
            &game_folder_paths.game_folder_path,
        )?);
    }

    // A solo world keeps no lists: its player is an operator
    if is_solo {
        app.init_resource::<Permissions>();
    } else {
        let permissions = Permissions::load(&game_folder_paths.game_folder_path)?;
        app.insert_resource(permissions);
    }

    let park = options.park.clone();
    let discarded = || park.as_ref().is_some_and(ServerPark::is_discarded);
    let (world_map, seed, generation, time, weather, saved_version) =
        load_world(&world_name, &game_folder_paths, &new_world, ephemeral)?;
    if discarded() {
        return Ok(());
    }
    let mut world_map = world_map;
    if ephemeral {
        world_map.kept_at_spawn =
            max_render_distance.min(crate::solo::world::data::MOST_KEPT_AT_SPAWN) as i32;
    }
    // The packs of its experience that came after the world was made, unless the packs are
    // picked for it (the games of the network)
    if let (Some(manifest), false) = (
        world_map.manifest.as_mut(),
        matches!(mods_source, ModSource::SelectedPacks(_)),
    ) {
        adopt_new_packs(manifest, &game_folder_paths);
    }
    // What the world has on, which each joining player is told; everything for a world made
    // before the modules
    let features = world_map.manifest.as_ref().map_or_else(
        shared::ActiveFeatures::all_default,
        shared::ActiveFeatures::from_manifest,
    );
    if let Some(manifest) = &world_map.manifest {
        warn_missing_packs(manifest, &game_folder_paths);
    }
    let enabled_packs = enabled_packs(&mods_source, world_map.manifest.as_ref(), &features);
    // The rules the world was saved with, less the moves of the modules it has off
    let rules = rules_of_world(
        world_map.manifest.as_ref(),
        &features,
        !options.network_packs.is_empty(),
    );
    info!(
        "The world {world_name} is a {} world: modules {:?}, packs {:?}",
        features.experience, features.enabled_modules, features.enabled_packs
    );
    app.insert_resource(rules);
    // The feature modules of the server, their gates and the routing of their messages
    crate::solo::modules::register_server_modules(&mut app, &features);
    app.insert_resource(features);
    app.insert_resource(world_map);
    app.insert_resource(seed);
    app.insert_resource(generation);
    app.insert_resource(ServerTime(time));
    app.init_resource::<RealtimeTick>();
    app.insert_resource(weather);

    // Before the first player joins, who is sent the content
    if let Some(files) = ContentFiles::start_with_packs(
        &game_folder_paths,
        content_source,
        enabled_packs.clone(),
        None,
    ) {
        app.insert_resource(files);
    }

    // The mod runtime is removed: single-player has no mods to start.
    let mut mods = Mods::start(None, ModLimits::default());
    mods.set_now(time);
    if !ephemeral {
        mods.load_states(
            &world_dir,
            &mut app.world_mut().resource_mut::<ServerWorldMap>(),
        );
    }
    if discarded() {
        return Ok(());
    }
    // the first player may join before the first tick
    mods.mark_events(&mut app.world_mut().resource_mut::<ServerWorldMap>().mod_events);
    app.insert_resource(mods);
    let spawn_at_rim = options.spawn_at_rim.clone();
    let vehicle_showground = options.vehicle_showground;
    app.insert_resource(options);

    // Before the first player joins, who is sent the sky wells of the worldgen mods
    let generator = app
        .world_mut()
        .resource_scope(|world, mut mods: Mut<Mods>| {
            let generation = world.resource::<WorldGeneration>().clone();
            let chunks = &mut world.resource_mut::<ServerWorldMap>().into_inner().chunks;
            load_generator(seed.0, Some(&generation), Some(&mut mods), chunks)
        });

    let void = app.world().resource::<WorldGeneration>().settings.preset
        == shared::world::WorldPreset::Void;
    if !ephemeral && !void && saved_version < old_islets::NO_ISLETS_VERSION {
        let map = &mut app.world_mut().resource_mut::<ServerWorldMap>();
        old_islets::clear(map, seed.0, generator.terrain(), &world_dir);
    }
    app.insert_resource(LoadedGenerator(generator));

    // Prepared in the menus: nothing is written before the player chose to play this world
    if let Some(park) = &park {
        info!("The world {world_name} is ready, waiting for its player to play it");
        if !park.wait() {
            info!("The world {world_name} was not played: stopping without writing");
            return Ok(());
        }
    }

    // Create save folder if does not already exist
    let players_dir = world_dir.join("players");
    if ephemeral {
        info!("The world {world_name} is ephemeral: nothing of it is written");
    } else if let Err(err) = std::fs::create_dir_all(&players_dir) {
        return Err(format!(
            "Could not create the save directory {} for world {world_name}: {err}",
            players_dir.display()
        ));
    }

    // The writer is dropped with the app, which waits for the last save to be written
    let writer = if ephemeral {
        WorldWriter::discarding()
    } else {
        WorldWriter::spawn(world_dir, saves)
    }
    .map_err(|err| format!("Could not start the world writer: {err}"))?;
    app.insert_resource(writer);
    app.insert_resource(Autosave {
        last_save_tick: time,
    });

    dispatcher::register_systems(&mut app);
    crate::solo::perf::plugin(&mut app);
    let _ = status;

    // The systems run one after the other on the thread of the server, not on Bevy's compute
    // pool: an integrated server shares it with its client, whose frames would wait for a tick
    // that makes chunks, and the tick for the frames
    for (_, schedule) in app.world_mut().resource_mut::<Schedules>().iter_mut() {
        schedule.set_executor(SingleThreadedExecutor::new());
    }

    app.run();
    Ok(())
}

/// The packs beside the base game whose content and mods a world runs, by id: those `source`
/// selects when it selects some, else those the world's `manifest` has on (`features`), else
/// every pack (`None`), as for a world made before the manifests.
fn enabled_packs(
    source: &ModSource,
    manifest: Option<&shared::WorldManifest>,
    features: &shared::ActiveFeatures,
) -> Option<Vec<String>> {
    match (source, manifest) {
        (ModSource::SelectedPacks(packs), _) => Some(packs.clone()),
        (_, Some(_)) => Some(features.enabled_packs.clone()),
        (_, None) => None,
    }
}

/// The rules a world starts with: those its `manifest` saved (the defaults without one), less
/// the moves of the modules `features` has off (`ActiveFeatures::apply_module_gates_to_rules`).
/// On a server of the `network`'s games, the portal gun reaches as near as it always did, unless
/// a mod of its pack sets the rule otherwise (`portal_far::rules::NETWORK_REACH`): their maps
/// keep their walls.
fn rules_of_world(
    manifest: Option<&shared::WorldManifest>,
    features: &shared::ActiveFeatures,
    network: bool,
) -> shared::world::WorldRules {
    let mut rules = manifest.map(|manifest| manifest.rules).unwrap_or_default();
    features.apply_module_gates_to_rules(&mut rules);
    if network {
        rules.portal_gun_reach = shared::world::portal_far::rules::NETWORK_REACH;
    }
    rules
}

/// The packs `manifest` has on that are not in the data folder of `paths`, by id: the world
/// keeps their blocks, items and mobs, which wait for the pack to come back.
fn missing_packs(manifest: &shared::WorldManifest, paths: &GameFolderPaths) -> Vec<String> {
    let Some(base) = content_folder(paths) else {
        return Vec::new();
    };
    let found = match shared::content::discover_pack_manifests(&base) {
        Ok(found) => found,
        Err(err) => {
            warn!("Could not read the manifests of the packs: {err}");
            return Vec::new();
        }
    };
    manifest
        .packs
        .iter()
        .filter(|pack| pack.enabled)
        .filter(|pack| {
            !found.iter().any(|known| {
                known.manifest.id == pack.id
                    || known.path.file_name() == Some(std::ffi::OsStr::new(&pack.id))
            })
        })
        .map(|pack| pack.id.clone())
        .collect()
}

/// Turns on in `manifest` the packs of its experience installed in the data folder of `paths`
/// that it does not list (`WorldManifest::adopt_new_packs`): a world saves its manifest, so
/// they are listed from then on, and one its player turns off stays off.
fn adopt_new_packs(manifest: &mut shared::WorldManifest, paths: &GameFolderPaths) {
    let Some(base) = content_folder(paths) else {
        return;
    };
    let Ok(installed) = shared::content::discover_pack_manifests(&base) else {
        return;
    };
    let adopted = manifest.adopt_new_packs(&shared::content::builtin_experiences(), &installed);
    if !adopted.is_empty() {
        info!(
            "The world gets the packs {adopted:?} of its experience, which came after it was made"
        );
    }
}

/// Warns of each pack `manifest` has on that is not in the data folder of `paths`.
fn warn_missing_packs(manifest: &shared::WorldManifest, paths: &GameFolderPaths) {
    for id in missing_packs(manifest, paths) {
        warn!(
            "The world has the pack {id} on, which is not installed: its blocks, items and mobs are kept until it is back"
        );
    }
}

/// The world saved under `world_name`, or a new one when nothing was saved yet, with its
/// seed, how it is generated, its time in ticks, its weather and its format version. Its chunks are read from their files as the
/// players need them.
fn load_world(
    world_name: &str,
    game_folder_paths: &GameFolderPaths,
    new_world: &NewWorldSettings,
    ephemeral: bool,
) -> Result<
    (
        ServerWorldMap,
        WorldSeed,
        WorldGeneration,
        u64,
        ServerWeather,
        u32,
    ),
    String,
> {
    // the cause alone, which names the file: the caller knows the world it asked for
    let world_dir = world_dir(game_folder_paths, world_name)?;
    let world_data = if ephemeral {
        new_world_data(world_name, new_world)
    } else {
        open_world(world_name, game_folder_paths, new_world).map_err(|err| err.to_string())?
    };
    let generation = WorldGeneration::new(
        world_data.generation.clone(),
        Biomes::of(world_data.generation.biomes),
    )?;

    // A world converted from a single file still holds its chunks, and had no chests or
    // furnaces
    let mut chunks = ChunkMap::default();
    chunks.set_underground(world_data.generation.underground());
    chunks.set_earth(world_data.generation.land());
    chunks.set_wind_rivers(world_data.generation.wind_rivers(world_data.seed.0));
    for (chunk_pos, chunk) in world_data.map {
        insert_with_contents(&mut chunks, chunk_pos, chunk, Default::default());
    }
    chunks.ziplines_mut().replace(world_data.ziplines);
    chunks.power_lines_mut().replace(world_data.power_lines);
    chunks.tracks_mut().replace(world_data.tracks);
    let mut world_map = ServerWorldMap {
        // the folder the world was loaded from, whatever name its file claims
        name: world_name.to_string(),
        chunks,
        sent_chunks: HashMap::new(),
        render_distances: Default::default(),
        headings: Default::default(),
        players: HashMap::new(),
        mobs: world_data.mobs.into_iter().collect(),
        orphaned_mobs: world_data.orphaned_mobs,
        saved_mob_names: world_data.mob_names.unwrap_or_default(),
        awake_mobs: Default::default(),
        unborn: crate::solo::mob::birth::Unborn::from_saved(world_data.unborn),
        changed_mobs: HashSet::new(),
        slain_mobs: HashSet::new(),
        moved_projectiles: HashSet::new(),
        mob_ends: HashMap::new(),
        fireball_bursts: HashMap::new(),
        sent_mobs: HashMap::new(),
        sent_players: HashMap::new(),
        dropped_items: DroppedItems::from_saved(world_data.dropped_items),
        tnt: Default::default(),
        giants: Default::default(),
        sent_items: HashMap::new(),
        dirty_chunks: HashSet::new(),
        plate_chunks: HashSet::new(),
        players_to_save: Vec::new(),
        accounts: HashMap::new(),
        parties: HashMap::new(),
        // an ephemeral world generates every chunk, and reads nothing
        saved: (!ephemeral).then(|| world_dir.clone()),
        ephemeral,
        kept_at_spawn: 0,
        numbers: Arc::new(SavedNumbers::open(
            world_data.block_names,
            world_data.item_names,
        )),
        spawn: spawn_position(world_data.seed.0, &generation),
        places: if ephemeral {
            Default::default()
        } else {
            crate::solo::world::home::Places::load(&world_dir)
        },
        disasters: {
            let mut disasters = crate::solo::world::disasters::Disasters::default();
            if !ephemeral {
                disasters
                    .settle_from_record(crate::solo::world::disasters::record::load(&world_dir));
            }
            disasters
        },
        trains: Default::default(),
        world_edit: Default::default(),
        agent_switches: Vec::new(),
        claude_messages: Vec::new(),
        home: Default::default(),
        recharges: Default::default(),
        feed_waits: Default::default(),
        trades: Default::default(),
        portal_shots: Vec::new(),
        far_shots: Default::default(),
        kept_portals: None,
        difficulty: world_data.difficulty,
        game_mode: world_data.game_mode,
        boss: crate::solo::mob::boss::Boss::saved(world_data.boss_defeated),
        guardians: crate::solo::mob::guardians::Guardians::saved(world_data.guardians_defeated),
        paper_maps: Default::default(),
        photos: Default::default(),
        fishing: Default::default(),
        ghosts: Default::default(),
        placed_maps: Default::default(),
        mod_uses: Vec::new(),
        mod_item_uses: Vec::new(),
        mod_mob_uses: Vec::new(),
        mod_cooldowns: HashMap::new(),
        mod_ticks: Vec::new(),
        rules: Default::default(),
        mod_events: Default::default(),
        squeezes: Vec::new(),
        realtime: 0,
        next_mover: 0,
        mod_spawns: HashMap::new(),
        duels: Default::default(),
        ender_chests: Default::default(),
        chest_teams: Default::default(),
        history: Default::default(),
        player_strikes: Vec::new(),
        training_reports: Vec::new(),
        bots: Default::default(),
        spells: Default::default(),
        day_frozen_at: None,
        day_time_asked: None,
        manifest: world_data.manifest,
    };
    cleanup_all_players_from_world(&mut world_map);
    // The block interactions of practice mode read the access marks from the chunk map
    *world_map.chunks.access_mut() = world_map.places.access.clone();
    // The rules saved in places.ron start running again with the world, from the checkpoint
    // kept with the world: the rules that already fired do not fire again.
    world_map.rules.set_rules(&world_map.places.rules);
    world_map.rules.restore(&world_map.places.rule_state);
    let world_builder = world_name == shared::world::meta::WORLD_BUILDER_WORLD;
    if world_builder && !ephemeral {
        // The one block under the player's feet: the empty Void world has no ground. A world
        // loaded into the builder keeps its own blocks around the spawn.
        use shared::world::{global_block_to_chunk_pos, BlockData, BlockDirection, BlockId};
        let pos = IVec3::new(0, crate::solo::world::generation::VOID_SPAWN_HEIGHT, 0);
        let chunk_pos = global_block_to_chunk_pos(&pos);
        if !world_map.chunks.is_chunk_loaded(chunk_pos) {
            world_map
                .chunks
                .insert_chunk(chunk_pos, shared::world::Chunk::new());
            world_map
                .chunks
                .set_block(pos, BlockData::new(BlockId::Stone, BlockDirection::Front));
            world_map.dirty_chunks.insert(chunk_pos);
        }
    }
    if !ephemeral {
        crate::solo::vehicles::save::load_vehicles(
            &world_dir,
            &mut world_map.chunks,
            &world_map.numbers.blocks,
        );
    }
    world_map.trains = crate::solo::trains::Trains::load(world_data.trains, &mut world_map.chunks);

    let weather = ServerWeather::from_saved(world_data.weather, &mut rand::thread_rng());
    Ok((
        world_map,
        world_data.seed,
        generation,
        world_data.time,
        weather,
        world_data.format_version,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::time::TimeUpdateStrategy;
    use std::net::Ipv4Addr;

    #[derive(Resource, Default)]
    struct FixedRuns(Vec<Duration>);

    /// The features of a world with the core alone on.
    fn core_only() -> shared::ActiveFeatures {
        shared::ActiveFeatures {
            enabled_modules: [shared::features::ids::CORE.to_string()].into(),
            enabled_packs: Vec::new(),
            ..shared::ActiveFeatures::all_default()
        }
    }

    #[test]
    fn a_world_starts_with_its_saved_rules_less_the_moves_of_its_modules_off() {
        use shared::world::{CombatStyle, WorldRules};
        let all = shared::ActiveFeatures::all_default();
        // a world made before the manifests: the default rules
        assert_eq!(rules_of_world(None, &all, false), WorldRules::default());

        let mut saved = WorldRules::default();
        saved.set_by_name("pvp", "false").unwrap();
        // everything on: the rules as saved
        let manifest = all.to_manifest(saved);
        let features = shared::ActiveFeatures::from_manifest(&manifest);
        assert_eq!(rules_of_world(Some(&manifest), &features, false), saved);

        // the core alone: the rules saved, less the moves of every module
        let manifest = core_only().to_manifest(saved);
        let features = shared::ActiveFeatures::from_manifest(&manifest);
        assert!(!features.is_enabled(shared::features::ids::MAGIC));
        let rules = rules_of_world(Some(&manifest), &features, false);
        assert!(!rules.pvp, "the saved rule is kept");
        assert!(!rules.hunger);
        assert_eq!(rules.get("gliding"), Some(false));
        assert_eq!(rules.get("grappling"), Some(false));
        assert_eq!(rules.combat, CombatStyle::Classic);

        // and so it is again once saved and read back
        let text = ron::ser::to_string(&manifest).unwrap();
        let read: shared::WorldManifest = ron::de::from_str(&text).unwrap();
        let features = shared::ActiveFeatures::from_manifest(&read);
        assert_eq!(rules_of_world(Some(&read), &features, false), rules);
    }

    #[test]
    fn the_portal_gun_has_no_limit_in_a_world_and_the_near_reach_in_a_game_of_the_network() {
        use shared::world::portal_far::rules::far_reach;
        let all = shared::ActiveFeatures::all_default();
        let world = rules_of_world(None, &all, false);
        assert_eq!(far_reach(&world), Some(f32::INFINITY));
        let manifest = all.to_manifest(world);
        let saved = rules_of_world(Some(&manifest), &all, false);
        assert_eq!(far_reach(&saved), Some(f32::INFINITY));
        // a game of the network shoots no far shot unless its pack says so
        assert_eq!(far_reach(&rules_of_world(None, &all, true)), None);
    }

    #[test]
    fn a_world_runs_the_packs_its_manifest_has_on_and_an_older_one_every_pack() {
        let all = shared::ActiveFeatures::all_default();
        assert_eq!(enabled_packs(&ModSource::Packs, None, &all), None);
        let manifest = core_only().to_manifest(Default::default());
        let features = shared::ActiveFeatures::from_manifest(&manifest);
        assert_eq!(
            enabled_packs(&ModSource::Packs, Some(&manifest), &features),
            Some(Vec::new())
        );
        let manifest = all.to_manifest(Default::default());
        let features = shared::ActiveFeatures::from_manifest(&manifest);
        assert_eq!(
            enabled_packs(&ModSource::Packs, Some(&manifest), &features),
            Some(all.enabled_packs.clone())
        );
        // a selection asked for wins
        let picked = ModSource::SelectedPacks(vec!["lobby".to_string()]);
        assert_eq!(
            enabled_packs(&picked, Some(&manifest), &features),
            Some(vec!["lobby".to_string()])
        );
        assert_eq!(
            enabled_packs(&picked, None, &all),
            Some(vec!["lobby".to_string()])
        );
    }

    /// A pack the world has on that is not installed is named, to be warned of; one it has
    /// off, or that is there, is not.
    #[test]
    fn the_packs_a_world_has_on_and_that_are_not_installed_are_named() {
        // the content files of the source tree, with the Abyss
        let paths = GameFolderPaths {
            game_folder_path: PathBuf::from("/nowhere"),
            assets_folder_path: PathBuf::from("/nowhere"),
        };
        let mut manifest = shared::WorldManifest::all_default();
        for (id, enabled) in [("ghost", true), ("gone", false)] {
            manifest.packs.push(shared::features::PackEntry {
                id: id.to_string(),
                version: "1.0.0".to_string(),
                enabled,
            });
        }
        assert_eq!(missing_packs(&manifest, &paths), ["ghost"]);
    }

    #[test]
    fn fixed_update_runs_once_per_tick_with_the_tick_duration() {
        let tick = REALTIME_TICK;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(tick))
            .init_resource::<FixedRuns>()
            .add_systems(
                FixedUpdate,
                |time: Res<Time<Fixed>>, mut runs: ResMut<FixedRuns>| runs.0.push(time.delta()),
            );
        set_fixed_timestep(&mut app);

        // the first update only starts the clock
        for _ in 0..=shared::REALTIME_TICKS_PER_SECOND {
            app.update();
        }

        let runs = &app.world().resource::<FixedRuns>().0;
        assert_eq!(runs.len() as u64, shared::REALTIME_TICKS_PER_SECOND);
        assert!(runs.iter().all(|delta| *delta == tick));
    }

    #[test]
    fn a_stall_under_the_catch_up_bound_runs_every_tick_it_missed() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO))
            .init_resource::<FixedRuns>()
            .add_systems(
                FixedUpdate,
                |time: Res<Time<Fixed>>, mut runs: ResMut<FixedRuns>| runs.0.push(time.delta()),
            );
        set_fixed_timestep(&mut app);
        app.update();
        // a stall of 251 ms: 15 ticks are run back to back
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            251,
        )));
        app.update();
        assert_eq!(app.world().resource::<FixedRuns>().0.len(), 15);
        // one of a second: only `MAX_CATCH_UP` of it
        app.world_mut().resource_mut::<FixedRuns>().0.clear();
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs(1)));
        app.update();
        let runs = app.world().resource::<FixedRuns>().0.len() as u32;
        assert!(
            (MAX_CATCH_UP.as_millis() as u32 * 60 / 1000..=19).contains(&runs),
            "{runs} ticks"
        );
    }

    #[test]
    fn one_real_time_tick_in_three_is_a_world_tick() {
        let world: Vec<u64> = (0..9)
            .filter(|&tick| RealtimeTick(tick).is_world_tick())
            .collect();
        assert_eq!(world, [0, 3, 6]);
        assert_eq!(WORLD_TICK_RATIO, 3);
    }

    #[test]
    fn the_socket_pair_is_two_neighbouring_ports() {
        let (game, status) = acquire_local_socket_pair(Ipv4Addr::LOCALHOST.into()).unwrap();

        assert_eq!(
            status.local_addr().unwrap().port(),
            game.local_addr().unwrap().port() + 1
        );
    }

    #[test]
    fn a_save_folder_that_cannot_be_created_is_an_error_naming_the_path() {
        let tmp = tempfile::tempdir().unwrap();
        let world = tmp.path().join("saves").join("w");
        std::fs::create_dir_all(&world).unwrap();
        // `players` is a regular file, so the folder cannot be created
        std::fs::write(world.join("players"), b"").unwrap();

        let err = init(
            UdpSocket::bind("127.0.0.1:0").unwrap(),
            GameServerConfig {
                world_name: "w".into(),
                is_solo: true,
                solo_host: None,
                saves: None,
                max_render_distance: shared::DEFAULT_MAX_RENDER_DISTANCE,
                max_players: shared::MAX_PLAYERS,
                new_world: Default::default(),
                auth: Default::default(),
                content: Default::default(),
                mods: Default::default(),
            },
            GameFolderPaths {
                game_folder_path: tmp.path().into(),
                assets_folder_path: tmp.path().into(),
            },
        )
        .unwrap_err();

        assert!(err.contains("players"), "{err}");
    }
}
