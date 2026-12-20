use crate::player::compass::LairPlace;
use bevy::prelude::*;
use bevy::window::ExitSystems;
use bevy_renet::netcode::ConnectToken;
#[cfg(test)]
use bevy_renet::netcode::NETCODE_KEY_BYTES;
use bevy_renet::netcode::{ClientAuthentication, NetcodeDisconnectReason, NetcodeErrorEvent};
use bevy_renet::RenetClient;
use rand::Rng;
use shared::world::lair;
use shared::world::{BiomeDef, Biomes, TerrainNoises, WorldGenSettings};
use shared::{GameServerConfig, SaveCounter, STC_AUTH_CHANNEL};

use crate::menus::solo::SelectedWorld;
use crate::mob::ClientMobs;
use crate::network::session::{
    end_session, ConnectError, Dismissal, SessionOrigin, UnreadableAnswer,
};
use crate::network::world::{update_world_from_network, DecodingChunkMessages};
use crate::network::CachedChatConversation;
use crate::player::skin::ChosenSkin;
use crate::portal::shot::ShotFired;
use crate::state::{GameState, PlayerNameSupplied};
use crate::ui::assets::load_font;
use crate::ui::widgets::toast::{show_toast, ToastKind};
use crate::world::lightning::Strike;
use crate::world::time::ClientTime;
use crate::world::weather::ClientWeather;
use crate::world::{
    BlockChanged, ChunkLoadEvent, RenderDistance, ServerRenderDistanceLimit, WorldBiomes,
    WorldRenderRequestUpdateEvent, WorldSkyWells,
};
use shared::messages::{
    AuthRegisterRequest, DroppedItemsUpdate, PlayerId, PlayerSpawnEvent, ServerToClientMessage,
};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::thread;
use std::thread::JoinHandle;
use web_time::SystemTime;
use web_time::{Duration, Instant};

use crate::world::ClientWorldMap;
use shared::GameFolderPaths;

use super::cleanup::{close_session_on_app_exit, join_local_server, ExitSent};
use super::leave::STOP_TIMEOUT;
use super::pump::connection_config;
use super::transport::{open_transport, ClientTransport};
use super::SendGameMessageExtension;

#[derive(Debug, Clone, PartialEq)]
pub enum TargetServerState {
    Initial,
    Establishing,
    ConnectionEstablished,
    FullyReady, // player has spawned
}

#[derive(Resource, Clone)]
pub struct CurrentPlayerProfile {
    pub id: PlayerId,
    pub name: String,
}

impl CurrentPlayerProfile {
    pub(crate) fn new() -> Self {
        let mut rng = rand::thread_rng();
        let id: u64 = rng.gen();
        Self {
            id,
            name: format!("Player-{id}"),
        }
    }

    /// The id the player connects with: always the solo player (`solo_player`), whatever its
    /// name, so that it stays the player of its worlds.
    pub(crate) fn id_in(&self, _origin: Option<&SessionOrigin>) -> PlayerId {
        super::solo_player::solo_player_id()
    }
}

/// The id of a player is the hash of its name, and its save file is named after it. Rust does
/// not promise that `DefaultHasher` gives the same values in every release: replacing it would
/// need a migration of the saved players.
pub(crate) fn hash_string_to_u64(input: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    input.hash(&mut hasher);
    hasher.finish()
}

impl FromWorld for CurrentPlayerProfile {
    fn from_world(world: &mut World) -> Self {
        let player_name = world.get_resource::<PlayerNameSupplied>();
        match player_name {
            Some(player_name) => Self {
                id: hash_string_to_u64(&player_name.name),
                name: player_name.name.clone(),
            },
            None => CurrentPlayerProfile::new(),
        }
    }
}

#[derive(Resource, Debug, Clone)]
pub struct TargetServer {
    pub address: Option<SocketAddr>,
    pub username: Option<String>,
    pub session_token: Option<u64>,
    pub state: TargetServerState,
}

pub fn add_base_netcode(app: &mut App) {
    let client = RenetClient::new(connection_config());
    app.insert_resource(client);

    // The client and its transport are serviced by the pump rather than by the plugins of
    // bevy_renet: also while the window gets no frames (`pump`)
    super::pump::pump_plugin(app);
    // The pump disconnects the transport on `AppExit` in `Last`: the session must be closed
    // before that. The window plugin writes `AppExit` in `Last` too (`ExitSystems`), so the
    // session must be closed after that, in the very frame the app exits.
    app.add_systems(
        Last,
        close_session_on_app_exit
            .run_if(on_message::<AppExit>)
            .after(ExitSystems)
            .before(super::pump::disconnect_on_exit),
    );

    app.add_systems(
        Update,
        show_unknown_biomes_warning
            .run_if(in_state(GameState::Game).and_then(resource_exists::<UnknownBiomesWarning>)),
    );

    // The username is taken from the player profile when the connection starts
    app.insert_resource(TargetServer {
        address: None,
        username: None,
        session_token: None,
        state: TargetServerState::Initial,
    });

    app.add_systems(
        Update,
        start_world_builder.run_if(in_state(GameState::Menu)),
    );
}

/// Starts the world builder on the first menu frame when the game was launched with
/// `--world-builder`: a fresh empty Void world in Creative, played as the selected solo world.
fn start_world_builder(
    builder: Option<Res<crate::state::WorldBuilder>>,
    mut started: Local<bool>,
    paths: Res<GameFolderPaths>,
    mut selected: ResMut<SelectedWorld>,
    mut commands: Commands,
    mut game: ResMut<NextState<GameState>>,
    mut menu: ResMut<NextState<crate::menus::MenuState>>,
) {
    let Some(builder) = builder.filter(|builder| builder.0.is_some()) else {
        return;
    };
    if !matches!(*game, NextState::Unchanged) {
        return;
    }
    *started = true;
    let saves = paths.game_folder_path.join(crate::constants::SAVE_PATH);
    let source = builder.0.as_deref().unwrap_or("").trim().to_string();
    let prepared = if source.is_empty() {
        crate::solo::world::template::reset_world_builder(&saves)
    } else {
        let path = std::path::PathBuf::from(&source);
        let path = if path.is_absolute() {
            path
        } else {
            std::env::current_dir()
                .map(|folder| folder.join(&path))
                .unwrap_or(path)
        };
        crate::solo::world::template::reset_world_builder_from(&saves, &path)
    };
    if let Err(err) = prepared {
        error!("Could not prepare the world builder world: {err}");
        return;
    }
    let name = shared::world::meta::WORLD_BUILDER_WORLD.to_string();
    crate::ui::menus::worlds::start_world(
        &name,
        &mut selected,
        &mut commands,
        &mut game,
        &mut menu,
    );
}

/// The noises of the world of `seed` made with `settings` and the biomes `defs` of the server,
/// with a warning when these are not all of the set of the world (`WorldGenSettings::biomes`):
/// the server runs mods, whose biomes are drawn as the server describes them but may look off.
/// Biomes that cannot be built are replaced by those of the set, with a warning too.
fn world_noises(
    seed: u32,
    settings: &WorldGenSettings,
    defs: Vec<BiomeDef>,
) -> (TerrainNoises, Option<String>) {
    let set = Biomes::of(settings.biomes);
    let unknown: Vec<String> = defs
        .iter()
        .filter(|def| set.id(&def.key).is_none())
        .map(|def| def.key.clone())
        .collect();
    match Biomes::from_defs(defs) {
        Ok(biomes) => {
            let warning = (!unknown.is_empty()).then(|| {
                crate::i18n::trf("connect.unknown_biomes", &[("biomes", &unknown.join(", "))])
            });
            (
                TerrainNoises::with(seed, settings, Arc::new(biomes)),
                warning,
            )
        }
        Err(err) => {
            let warning = crate::i18n::trf("connect.invalid_biomes", &[("error", &err)]);
            (TerrainNoises::with(seed, settings, set), Some(warning))
        }
    }
}

/// A warning about the biomes of the server joined, shown once the game is on screen.
#[derive(Resource)]
pub struct UnknownBiomesWarning(pub String);

fn show_unknown_biomes_warning(
    mut commands: Commands,
    warning: Res<UnknownBiomesWarning>,
    assets: Res<AssetServer>,
) {
    show_toast(
        &mut commands,
        &warning.0,
        ToastKind::Error,
        load_font(&assets),
    );
    commands.remove_resource::<UnknownBiomesWarning>();
}

/// The thread of the embedded solo server, with the error it stopped on.
#[derive(Resource)]
pub struct LocalServerHandle(pub Option<JoinHandle<Result<(), String>>>);

/// The address the embedded solo server listens on: a server left running by a session that
/// ended is told to stop there, once the session's own address is forgotten.
#[derive(Resource)]
pub struct LocalServerAddress(pub SocketAddr);

/// The saves the embedded solo server of the session finished writing, until its thread is
/// joined.
#[derive(Resource, Clone)]
pub struct LocalSaves(pub SaveCounter);

/// The player of the embedded solo server of the session, and whether its world is open to
/// friends (`network::friends`): the server reads it.
#[derive(Resource, Clone)]
pub struct LocalSoloHost(pub shared::SoloHost);

/// Forgets the saves of the embedded server once its thread is joined: a server session after a
/// world has no saves to watch. Runs in `First`, before a world launched in the frame joins the
/// last server and starts its own.
pub fn forget_the_saves_of_a_joined_server(
    local_server: Option<Res<LocalServerHandle>>,
    mut commands: Commands,
) {
    if local_server.is_none_or(|local_server| local_server.0.is_none()) {
        commands.remove_resource::<LocalSaves>();
    }
}

/// The world opened waits for the server of the last one, told to stop, to finish saving: since
/// the world was asked for.
#[derive(Resource)]
pub struct LastWorldClosing {
    pub since: Instant,
}

/// Starts the embedded server of the selected world, or ends the session: `WorldFailed` without
/// a world, `NoConnection` without a socket. While the server of the last session still runs,
/// the world waits for it (`LastWorldClosing`) when it was told to stop (`ExitSent`), and runs
/// again every frame until that server is joined; `WorldBusy` after `STOP_TIMEOUT`, or at once
/// for a server never told. Stands down when the session already ended this frame.
pub fn launch_local_server_system(
    mut commands: Commands,
    mut target: ResMut<TargetServer>,
    selected_world: Res<SelectedWorld>,
    paths: Res<GameFolderPaths>,
    local_server: Option<ResMut<LocalServerHandle>>,
    origin: Option<Res<SessionOrigin>>,
    exit_sent: Option<Res<ExitSent>>,
    closing: Option<Res<LastWorldClosing>>,
    profile: Option<Res<CurrentPlayerProfile>>,
    (prepared, backstage): (
        Option<ResMut<super::prepare::PreparedWorld>>,
        Option<Res<super::prepare::Backstage>>,
    ),
    mut game_state: ResMut<NextState<GameState>>,
) {
    if target.address.is_some() {
        debug!("Skipping launch local server");
        return;
    }
    // the session ended this frame (a cancel, a quit): no server is started that no one would
    // tell to stop
    if !matches!(*game_state, NextState::Unchanged) {
        return;
    }

    // Two servers on the same save folder would corrupt it; one that already stopped is joined.
    if let Some(mut local_server) = local_server {
        if local_server.0.as_ref().is_some_and(JoinHandle::is_finished) {
            if let Some(handle) = local_server.0.take() {
                join_local_server(handle);
            }
        }
        if local_server.0.is_some() {
            let since = closing
                .as_ref()
                .map_or_else(Instant::now, |closing| closing.since);
            if exit_sent.is_some() && since.elapsed() < STOP_TIMEOUT {
                if closing.is_none() {
                    info!("Waiting for the last world to be saved before opening this one");
                    commands.insert_resource(LastWorldClosing { since });
                }
                return;
            }
            error!("The previous local server is still running, not starting another one");
            commands.remove_resource::<LastWorldClosing>();
            fail_launch(
                &mut commands,
                &mut game_state,
                origin.as_deref(),
                ConnectError::WorldBusy,
            );
            return;
        }
    }
    commands.remove_resource::<LastWorldClosing>();

    // the server prepared in the menus (`super::prepare`) runs, unless it is of another world or
    // player, or stopped on an error, which a server started now tells
    if let Some(mut prepared) = prepared {
        let player = profile.as_ref().map(|profile| profile.name.clone());
        let usable = selected_world.name.as_ref() == Some(&prepared.name)
            && prepared.player == player
            && prepared
                .handle
                .as_ref()
                .is_some_and(|handle| !handle.is_finished());
        commands.remove_resource::<super::prepare::PreparedWorld>();
        if let Some(handle) = prepared.handle.take().filter(|_| usable) {
            // a session loaded behind the menus runs its world once played
            if backstage.is_none_or(|backstage| backstage.park != prepared.park) {
                info!(
                    "Playing the world {} prepared in the background",
                    prepared.name
                );
                prepared.park.claim();
            }
            commands.insert_resource(LocalSaves(prepared.saves.clone()));
            match &prepared.solo_host {
                Some(solo_host) => commands.insert_resource(LocalSoloHost(solo_host.clone())),
                None => commands.remove_resource::<LocalSoloHost>(),
            }
            commands.insert_resource(LocalServerHandle(Some(handle)));
            commands.insert_resource(LocalServerAddress(prepared.addr));
            commands.remove_resource::<ExitSent>();
            target.address = Some(prepared.addr);
            return;
        }
        // not played: it stops on its own, having written nothing
        prepared.park.discard();
    }

    let mut fail = |error: ConnectError| {
        fail_launch(&mut commands, &mut game_state, origin.as_deref(), error);
    };

    let Some(world_name) = selected_world.name.clone() else {
        error!("No world selected, unable to launch the local server");
        fail(ConnectError::WorldFailed(
            crate::i18n::tr("connect.no_world").to_string(),
        ));
        return;
    };
    info!("Launching local server with world: {}", world_name);

    let socket = std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
        .and_then(|socket| Ok((socket.local_addr()?, socket)));
    let (addr, socket) = match socket {
        Ok(socket) => socket,
        Err(err) => {
            error!("Could not open a socket for the local server: {err}");
            fail(ConnectError::NoConnection(err.to_string()));
            return;
        }
    };
    debug!("Obtained UDP socket: {}", addr);

    let paths = paths.clone();
    super::solo_player::adopt_older_player(&paths, &world_name);
    let saves = SaveCounter::default();
    commands.insert_resource(LocalSaves(saves.clone()));
    // the player of a world is the solo player (`CurrentPlayerProfile::id_in`)
    let solo_host = profile.map(|_| shared::SoloHost::new(super::solo_player::solo_player_id()));
    match &solo_host {
        Some(solo_host) => commands.insert_resource(LocalSoloHost(solo_host.clone())),
        None => commands.remove_resource::<LocalSoloHost>(),
    }
    let handle = thread::spawn(move || {
        let config = solo_config(world_name, solo_host, saves, &paths);
        let result = crate::local_server::run(socket, config, paths);
        if let Err(err) = &result {
            error!("Local server did not start: {err}");
        }
        result
    });
    commands.insert_resource(LocalServerHandle(Some(handle)));
    commands.insert_resource(LocalServerAddress(addr));
    // told nothing yet, unlike a server of an earlier session joined above
    commands.remove_resource::<ExitSent>();

    target.address = Some(addr);
}

/// The config of the embedded server of the solo world `world_name`, played by `solo_host`.
pub(crate) fn solo_config(
    world_name: String,
    solo_host: Option<shared::SoloHost>,
    saves: SaveCounter,
    paths: &GameFolderPaths,
) -> GameServerConfig {
    GameServerConfig {
        world_name,
        is_solo: true,
        solo_host,
        saves: Some(saves),
        // the player's own world: whatever the player may choose
        max_render_distance: crate::constants::MAX_CHUNK_RENDER_DISTANCE_RADIUS,
        max_players: shared::MAX_PLAYERS,
        new_world: Default::default(),
        // A solo world is always in offline mode
        auth: shared::ServerAuth::Offline,
        // the tests share the content of their process: they keep the one it started with
        content: if cfg!(test) {
            shared::ContentSource::Initial
        } else {
            shared::ContentSource::WatchedFiles
        },
        // no mods: the game is single-player with the content it ships
        mods: shared::ModSource::Off,
    }
}

pub fn poll_network_messages(
    mut commands: Commands,
    mut client: ResMut<RenetClient>,
    mut world: ResMut<ClientWorldMap>,
    mut ev_render: MessageWriter<WorldRenderRequestUpdateEvent>,
    mut ev_chunk_load: MessageWriter<ChunkLoadEvent>,
    mut ev_player_spawn: MessageWriter<PlayerSpawnEvent>,
    mut mobs: ResMut<ClientMobs>,
    mut news: ResMut<crate::player::PlayerNews>,
    mut ev_block_changed: MessageWriter<BlockChanged>,
    (mut ev_dropped_items, mut ev_item_motions, mut clock, time): (
        MessageWriter<DroppedItemsUpdate>,
        MessageWriter<shared::messages::ItemMotions>,
        Option<ResMut<crate::player::interpolation::RemoteClock>>,
        Res<Time<Real>>,
    ),
    mut chat: ResMut<CachedChatConversation>,
    mut client_time: ResMut<ClientTime>,
    mut weather: ResMut<ClientWeather>,
    mut ev_strike: MessageWriter<Strike>,
    mut decoding: ResMut<DecodingChunkMessages>,
    (mut ev_shots, mut ledger, target, (tick_buffer, sync), own_player, mut replays): (
        MessageWriter<ShotFired>,
        Option<ResMut<crate::world::prediction::BlockPredictionLedger>>,
        Res<TargetServer>,
        (
            Option<Res<crate::network::buffered_client::PlayerTickInputsBuffer>>,
            Option<Res<crate::player::OwnSync>>,
        ),
        Query<&shared::players::Player, With<crate::player::CurrentPlayerMarker>>,
        ResMut<crate::replay::Replays>,
    ),
) {
    let own = crate::network::world::OwnEdits {
        ledger: ledger.as_deref_mut(),
        me: target.session_token,
        last_seq: tick_buffer.map_or(0, |buffer| buffer.last_seq),
        acknowledged: sync.map_or(0, |sync| sync.acknowledged()),
        near: own_player
            .single()
            .ok()
            .map(|player| bevy::math::bounding::Aabb3d::new(player.position, player.half_size())),
    };
    update_world_from_network(
        &mut commands,
        &mut client,
        &mut world,
        &mut ev_render,
        &mut ev_chunk_load,
        &mut ev_player_spawn,
        &mut mobs,
        &mut news,
        &mut ev_block_changed,
        (&mut ev_dropped_items, &mut ev_item_motions),
        clock
            .as_deref_mut()
            .map(|clock| (clock, time.elapsed_secs_f64())),
        &mut chat,
        &mut client_time,
        &mut weather,
        &mut ev_strike,
        &mut decoding,
        &mut ev_shots,
        own,
        &mut replays,
    );
}

/// Ends the session whose world could not be launched as `error`, or goes back to the menu.
fn fail_launch(
    commands: &mut Commands,
    game_state: &mut NextState<GameState>,
    origin: Option<&SessionOrigin>,
    error: ConnectError,
) {
    match origin {
        Some(origin) => {
            end_session(commands, game_state, origin, Some(error));
        }
        None => game_state.set(GameState::Menu),
    }
}

#[cfg(not(test))]
fn authentication(
    addr: SocketAddr,
    client_id: u64,
    _current_time: Duration,
) -> Result<ClientAuthentication, String> {
    Ok(ClientAuthentication::Unsecure {
        server_addr: addr,
        client_id,
        user_data: None,
        protocol_id: shared::PROTOCOL_HASH,
    })
}

/// As the game's, `Unsecure`, whose token gives a silent peer 15 s: the e2e clients compile the
/// pipelines of a quality of the shaders within one frame, which lavapipe takes longer for on a
/// busy machine.
#[cfg(test)]
fn authentication(
    addr: SocketAddr,
    client_id: u64,
    current_time: Duration,
) -> Result<ClientAuthentication, String> {
    let connect_token = ConnectToken::generate(
        current_time,
        shared::PROTOCOL_HASH,
        300,
        client_id,
        120,
        vec![addr],
        None,
        &[0; NETCODE_KEY_BYTES],
    )
    .map_err(|err| err.to_string())?;
    Ok(ClientAuthentication::Secure { connect_token })
}

/// Opens a connection to the local server at `addr` as `client_id`: a new client and its
/// transport.
pub fn open_connection(
    addr: SocketAddr,
    client_id: u64,
) -> Result<(RenetClient, ClientTransport), String> {
    let current_time = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    let authentication = authentication(addr, client_id, current_time)?;
    info!(
        "Attempting to connect to: {} with data {:?}",
        addr, authentication
    );
    let transport = open_transport(current_time, authentication, addr)?;
    Ok((RenetClient::new(connection_config()), transport))
}

/// Connects to the local server of the session, or ends it with `NoConnection`. Stands down when
/// the session already ended this frame, the launch of its world failed, or while its world
/// waits for the last one to close (`LastWorldClosing`).
pub fn init_server_connection(
    mut commands: Commands,
    mut target: ResMut<TargetServer>,
    current_player_id: Res<CurrentPlayerProfile>,
    origin: Option<Res<SessionOrigin>>,
    closing: Option<Res<LastWorldClosing>>,
    mut game_state: ResMut<NextState<GameState>>,
) {
    if !matches!(*game_state, NextState::Unchanged) || closing.is_some() {
        return;
    }
    let connection = match target.address {
        Some(addr) => open_connection(addr, current_player_id.id_in(origin.as_deref())),
        None => Err("no server to connect to".to_string()),
    };
    let (client, transport) = match connection {
        Ok(connection) => connection,
        Err(reason) => {
            error!("Could not open a connection, back to the menu: {reason}");
            match origin {
                Some(origin) => {
                    let error = Some(ConnectError::NoConnection(reason));
                    end_session(&mut commands, &mut game_state, &origin, error);
                }
                None => game_state.set(GameState::Menu),
            }
            return;
        }
    };

    // Each of them replaces the one of the previous session
    commands.insert_resource(client);
    commands.insert_resource(transport);
    commands.insert_resource(CachedChatConversation::default());
    info!("Network subsystem initialized");
}

/// Logs transport errors, only while in game: outside of it the client is expected to be
/// disconnected or connecting.
pub fn network_failure_handler(
    renet_error: On<NetcodeErrorEvent>,
    game_state: Res<State<GameState>>,
) {
    if *game_state.get() != GameState::Game {
        return;
    }
    error!("network error: {}", *renet_error);
}

pub fn establish_authenticated_connection_to_server(
    mut client: ResMut<RenetClient>,
    transport: Option<Res<ClientTransport>>,
    mut target: ResMut<TargetServer>,
    current_profile: Res<CurrentPlayerProfile>,
    render_distance: Res<RenderDistance>,
    chosen_skin: Res<ChosenSkin>,
    mut commands: Commands,
    mut ev_spawn: MessageWriter<PlayerSpawnEvent>,
    mut client_time: ResMut<ClientTime>,
    mut world_map: ResMut<ClientWorldMap>,
    mut refusal_logged: Local<bool>,
    origin: Option<Res<SessionOrigin>>,
    (paths, mut decoding, mut replays): (
        Option<Res<GameFolderPaths>>,
        Option<ResMut<DecodingChunkMessages>>,
        Option<ResMut<crate::replay::Replays>>,
    ),
) {
    if target.session_token.is_some() {
        trace!(
            "Successfully acquired a session token as {}",
            target.username.as_deref().unwrap_or_default()
        );
        return;
    }

    // The server drops a client whose name it refuses (invalid or already in use); a connection
    // that gave up on a silent server is no refusal
    let refused = transport.is_some_and(|transport| {
        transport.disconnect_reason() == Some(NetcodeDisconnectReason::DisconnectedByServer)
    });
    if target.state == TargetServerState::Establishing && refused {
        if !*refusal_logged {
            warn!("The server closed the connection before authentication: is the player name valid and not already in use?");
            *refusal_logged = true;
        }
    } else {
        *refusal_logged = false;
    }

    while let Some(received) = client.receive_game_message_by_channel(STC_AUTH_CHANNEL) {
        // A server of another build of the game under the same protocol: its answer to the
        // join cannot be read, and waiting would only end on a silent server's timeout
        let Ok(message) = received else {
            commands.insert_resource(UnreadableAnswer);
            break;
        };
        match message {
            // The server asks who the player is as soon as it is connected
            ServerToClientMessage::AuthChallenge { .. }
                if target.state == TargetServerState::Initial =>
            {
                target.state = TargetServerState::Establishing;
                let username = target
                    .username
                    .get_or_insert_with(|| current_profile.name.clone())
                    .clone();
                let auth_msg = AuthRegisterRequest {
                    username,
                    render_distance: render_distance.distance,
                    skin: chosen_skin.skin.clone(),
                    proof: None,
                    chunk_cache: true,
                };
                info!("Sending auth request as {}", auth_msg.username);
                client.send_game_message(auth_msg.into());
            }
            ServerToClientMessage::AuthRegisterResponse(message) => {
                target.username = Some(message.username);
                target.session_token = Some(message.session_token);
                target.state = TargetServerState::ConnectionEstablished;
                client_time.0 = message.tick;
                // until the server says the day stands still
                commands.insert_resource(crate::world::time::DayStill(false));
                commands.insert_resource(ServerRenderDistanceLimit(message.max_render_distance));
                let (noises, warning) = {
                    shared::perf_scope!("client.net.world_noises");
                    world_noises(message.seed, &message.generation, message.biomes)
                };
                let noises = Arc::new(noises);
                let underground = message.generation.underground();
                world_map.blocks.set_underground(underground);
                world_map.blocks.set_earth(message.generation.land());
                world_map
                    .blocks
                    .set_zones(shared::world::sky_wells::zones_of(&message.sky_wells));
                world_map
                    .blocks
                    .set_wind_rivers(message.generation.wind_rivers(message.seed));
                // the bodies and the vault the server's worldgen mods declare
                world_map.blocks.set_bodies(
                    shared::world::Bodies::default()
                        .with_declared(message.bodies)
                        .with_solar(message.solar),
                );
                world_map.blocks.set_vault(message.vault);
                let lair = {
                    shared::perf_scope!("client.net.lair");
                    message
                        .generation
                        .dungeons
                        .then(|| lair::heart(lair::centre(message.seed, &noises, underground)))
                };
                commands.insert_resource(LairPlace(lair));
                commands.insert_resource(WorldBiomes(noises));
                commands.insert_resource(WorldSkyWells(Arc::from(message.sky_wells)));
                if let Some(warning) = warning {
                    warn!("{warning}");
                    commands.insert_resource(UnknownBiomesWarning(warning));
                }
                // what the world has on, which the menus and the HUD follow, and its rules
                commands.insert_resource(message.active_features);
                commands.insert_resource(message.rules);
                // what the maps remember of this world
                let land = crate::ui::hud::minimap::memory::LandKey::of(
                    origin.as_deref(),
                    message.seed,
                    message.world_cache,
                );
                if let Some(land) = land {
                    commands.insert_resource(land);
                } else {
                    commands.remove_resource::<crate::ui::hud::minimap::memory::LandKey>();
                }
                // the server waits to hear which chunks of its world are kept
                if let (Some(key), Some(paths)) = (message.world_cache, paths.as_deref()) {
                    let spawn = message
                        .players
                        .iter()
                        .find(|player| player.id == message.session_token)
                        .map(|player| player.data.position);
                    let (cache, held) =
                        super::chunk_cache::open_session_cache(paths, key, None, spawn);
                    if let Some(decoding) = decoding.as_mut() {
                        decoding.keep_from(Arc::clone(&cache.world));
                    }
                    commands.insert_resource(cache);
                    client.send_game_message(held);
                }
                // Joined in the middle of a storm: the storm is there at once
                commands.insert_resource(ClientWeather::settled(message.weather));
                // `timestamp_ms` is not used yet: the clock starts at the server's tick as it
                // was when the response left, so it lags by the latency
                if let Some(replays) = replays.as_mut() {
                    let own = message.session_token;
                    (replays.tape).start_from(own, &message.players, message.weather);
                }
                for player in message.players {
                    ev_spawn.write(player);
                }
                info!("Connected! {:?}", target);
            }
            // banned, or not on the whitelist: the session ends with the reason
            ServerToClientMessage::Dismissed(reason) => {
                commands.insert_resource(Dismissal(reason));
            }
            other => {
                // Only the variant name: the content comes from a server we do not trust
                let debug = format!("{other:?}");
                let kind = debug.split(['(', ' ']).next().unwrap_or_default();
                warn!("Ignoring an unexpected {kind} message on the authentication channel");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::state::app::StatesPlugin;
    use std::sync::mpsc::channel;
    use web_time::Duration;

    #[test]
    fn the_biomes_the_server_descibes_are_kept_and_bad_ones_fall_back_to_the_set() {
        let settings = WorldGenSettings::default();
        let set = Biomes::of(settings.biomes).defs().to_vec();
        let (_, warning) = world_noises(42, &settings, set.clone());
        assert_eq!(warning, None);

        let mut defs = set.clone();
        let mut badlands = BiomeDef::new("mymod:badlands", "Badlands");
        badlands.climate = vec![Default::default()];
        badlands.priority = 5;
        defs.push(badlands);
        let (noises, warning) = world_noises(42, &settings, defs);
        assert!(warning.unwrap().contains("mymod:badlands"));
        let biome = noises.column_shape(100, 100).biome;
        assert_eq!(noises.biomes().get(biome).key, "mymod:badlands");

        let mut broken = set;
        broken[0].sub_biomes = vec![("mymod:nowhere".into(), 0.5)];
        let (noises, warning) = world_noises(42, &settings, broken);
        assert!(warning.unwrap().contains("invalid"));
        assert_eq!(noises.biomes().defs(), Biomes::of(settings.biomes).defs());
    }

    /// The saves of a world go with its server: once it is joined in the menus, a server session
    /// entered next finds none.
    #[test]
    fn the_saves_of_a_world_go_once_its_server_is_joined() {
        let (release, wait) = channel::<()>();
        let server = thread::spawn(move || {
            let _ = wait.recv();
            Ok(())
        });
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(GameState::Menu)
            .insert_resource(LocalServerHandle(Some(server)))
            .insert_resource(LocalSaves(SaveCounter::default()))
            .add_systems(
                First,
                forget_the_saves_of_a_joined_server.run_if(resource_exists::<LocalSaves>),
            )
            .add_systems(Update, crate::network::finish_stopping_local_server);
        for _ in 0..3 {
            app.update();
            assert!(app.world().contains_resource::<LocalSaves>());
        }

        release.send(()).unwrap();
        let start = Instant::now();
        while app.world().resource::<LocalServerHandle>().0.is_some() {
            assert!(start.elapsed() < Duration::from_secs(10), "never joined");
            app.update();
            thread::sleep(Duration::from_millis(5));
        }
        app.update();
        assert!(!app.world().contains_resource::<LocalSaves>());
    }
}
