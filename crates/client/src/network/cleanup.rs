use crate::network::leave::{Quitting, STOP_TIMEOUT};
use crate::network::{
    open_connection, CurrentPlayerProfile, LocalServerAddress, LocalServerHandle,
    SendGameMessageExtension, TargetServer, TargetServerState,
};
use bevy::prelude::*;
use bevy_renet::RenetClient;
use shared::messages::ClientToServerMessage;
use web_time::{Duration, Instant};

use super::transport::ClientTransport;
use super::{buffered_client::PlayerTickInputsBuffer, UnacknowledgedInputs};

/// Exit reached the local server of an ended session: its thread is waited for, never connected
/// to again.
#[derive(Resource)]
pub struct ExitSent;

/// Ends the session when the player leaves the game or cancels the connection: tells the
/// server, unless leaving the game told the local server already, and resets the connection
/// state. Never waits for the embedded server: one still saving is joined from the menu
/// (`finish_stopping_local_server`).
pub fn terminate_server_connection(
    mut commands: Commands,
    mut target: ResMut<TargetServer>,
    mut unacknowledged_inputs: ResMut<UnacknowledgedInputs>,
    mut current_frame: ResMut<PlayerTickInputsBuffer>,
    client: Option<ResMut<RenetClient>>,
    transport: Option<ResMut<ClientTransport>>,
    local_server: Option<ResMut<LocalServerHandle>>,
    address: Option<Res<LocalServerAddress>>,
    exit_sent: Option<Res<ExitSent>>,
) {
    info!("Terminating server connection");
    let left = stop_session(
        client.map(ResMut::into_inner),
        transport.map(ResMut::into_inner),
        local_server.map(ResMut::into_inner),
        goes_to_local_server(&target, address.as_deref()),
        exit_sent.is_some(),
    );
    match left {
        LocalServerLeft::Done => {
            drop_connection(&mut commands);
            commands.remove_resource::<ExitSent>();
        }
        LocalServerLeft::Told => {
            drop_connection(&mut commands);
            commands.insert_resource(ExitSent);
        }
        LocalServerLeft::Untold => {}
    }

    target.address = None;
    target.username = None;
    target.session_token = None;
    target.state = TargetServerState::Initial;

    unacknowledged_inputs.0.clear();
    current_frame.end_session();
}

/// Removes the connection of an ended session, so that it is not updated any more.
fn drop_connection(commands: &mut Commands) {
    commands.remove_resource::<RenetClient>();
    commands.remove_resource::<ClientTransport>();
}

/// Closes the session when the app exits, which never goes through `OnExit(GameState::Game)`.
/// Runs before the netcode plugin disconnects the transport.
///
/// A quit asked by the window or the main menu (`Quitting`) already waited for the world to be
/// saved, or was asked to quit at once: only an exit that did not come through it (Ctrl+C in the
/// terminal) waits here, up to `STOP_TIMEOUT`, for the embedded server it told to stop.
pub fn close_session_on_app_exit(
    client: Option<ResMut<RenetClient>>,
    transport: Option<ResMut<ClientTransport>>,
    local_server: Option<ResMut<LocalServerHandle>>,
    target: Res<TargetServer>,
    address: Option<Res<LocalServerAddress>>,
    exit_sent: Option<Res<ExitSent>>,
    quitting: Option<Res<Quitting>>,
) {
    info!("App exiting, closing the session");
    let mut local_server = local_server.map(ResMut::into_inner);
    // The connection is kept: the netcode plugin still needs the transport to disconnect.
    let left = stop_session(
        client.map(ResMut::into_inner),
        transport.map(ResMut::into_inner),
        local_server.as_deref_mut(),
        goes_to_local_server(&target, address.as_deref()),
        exit_sent.is_some(),
    );
    if quitting.is_some() {
        return;
    }
    // the app's last frame: the process must not end while the world is written
    if let (LocalServerLeft::Told, Some(local_server)) = (left, local_server) {
        if let Some(handle) = local_server.0.take() {
            local_server.0 = wait_for_local_server(handle, STOP_TIMEOUT);
        }
    }
}

/// Whether the connection of the session goes to the embedded server: the session opened a
/// world rather than joined a server.
pub(crate) fn goes_to_local_server(
    target: &TargetServer,
    address: Option<&LocalServerAddress>,
) -> bool {
    matches!((target.address, address), (Some(target), Some(local)) if target == local.0)
}

/// What the end of a session leaves of the embedded server.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum LocalServerLeft {
    /// Nothing for this connection to do: no embedded server runs, or one runs that a connection
    /// to another server cannot tell, which `finish_stopping_local_server` tells on a connection
    /// of its own.
    Done,
    /// It was told to stop and still saves: its thread is waited for.
    Told,
    /// It still runs and was not told: the connection, not established yet, is kept to tell it.
    Untold,
}

/// Tells the server that the player leaves, unless the embedded server it goes to
/// (`to_local_server`) was `told` already, then joins the thread of the embedded server if it
/// finished. Never waits for it.
///
/// `Exit` cannot be sent before the connection is established. The embedded server is then
/// left running and its handle is kept, so that `finish_stopping_local_server` can stop it
/// later. So is the handle of an embedded server left running by an earlier session while this
/// one joined another server, and that of a server still saving.
fn stop_session(
    client: Option<&mut RenetClient>,
    transport: Option<&mut ClientTransport>,
    local_server: Option<&mut LocalServerHandle>,
    to_local_server: bool,
    told: bool,
) -> LocalServerLeft {
    let mut exit_sent = false;
    if !(told && to_local_server) {
        if let (Some(client), Some(transport)) = (client, transport) {
            exit_sent = send_exit(client, transport);
        }
    }
    let told = told || (exit_sent && to_local_server);

    let Some(local_server) = local_server else {
        return LocalServerLeft::Done;
    };
    let Some(handle) = local_server.0.as_ref() else {
        return LocalServerLeft::Done;
    };
    if handle.is_finished() {
        if let Some(handle) = local_server.0.take() {
            join_local_server(handle);
        }
        LocalServerLeft::Done
    } else if told {
        LocalServerLeft::Told
    } else {
        warn!("The local server was not told to stop, it is still running");
        // a connection to another server cannot tell it
        if to_local_server {
            LocalServerLeft::Untold
        } else {
            LocalServerLeft::Done
        }
    }
}

/// Tells the server that the player leaves, sending the message right away since the regular
/// send system may not run again. Returns whether it was sent: never before the connection is
/// established.
pub(crate) fn send_exit(client: &mut RenetClient, transport: &mut ClientTransport) -> bool {
    if !client.is_connected() {
        return false;
    }
    client.send_game_message(ClientToServerMessage::Exit);
    match transport.send_packets(client) {
        Ok(()) => true,
        Err(err) => {
            error!("Could not send the exit message: {err}");
            false
        }
    }
}

/// Stops an embedded server that was still running when its session ended, as soon as the
/// connection to it is established, then removes the connection. A connection that gave up
/// before the server answered (a world slow to load), or that another session replaced and
/// removed, is opened again. A server told already (`ExitSent`) is only joined once it
/// finished. Does not block: runs every frame in the menu.
pub fn finish_stopping_local_server(
    mut commands: Commands,
    client: Option<ResMut<RenetClient>>,
    transport: Option<ResMut<ClientTransport>>,
    local_server: Option<ResMut<LocalServerHandle>>,
    address: Option<Res<LocalServerAddress>>,
    profile: Option<Res<CurrentPlayerProfile>>,
    exit_sent: Option<Res<ExitSent>>,
    mut open_failed: Local<bool>,
) {
    let Some(mut local_server) = local_server else {
        return;
    };
    let Some(handle) = local_server.0.as_ref() else {
        return;
    };
    if handle.is_finished() {
        if let Some(handle) = local_server.0.take() {
            join_local_server(handle);
        }
        drop_connection(&mut commands);
        commands.remove_resource::<ExitSent>();
        return;
    }
    if exit_sent.is_some() {
        return;
    }

    match (client, transport) {
        (Some(mut client), Some(mut transport)) if !client.is_disconnected() => {
            if client.is_connected() {
                info!("Stopping the local server left running by a cancelled connection");
                client.send_game_message(ClientToServerMessage::Exit);
                if let Err(err) = transport.send_packets(&mut client) {
                    error!("Could not send the exit message: {err}");
                }
                drop_connection(&mut commands);
            }
        }
        _ => {
            let (Some(LocalServerAddress(addr)), Some(_)) =
                (address.as_deref(), profile.as_deref())
            else {
                return;
            };
            // the server of a solo world, which the player joins as the solo player
            match open_connection(*addr, super::solo_player::solo_player_id()) {
                Ok((client, transport)) => {
                    info!("Connecting again to the local server left running, to stop it");
                    commands.insert_resource(client);
                    commands.insert_resource(transport);
                    *open_failed = false;
                }
                // tried again every frame: said once
                Err(err) if !*open_failed => {
                    error!("Could not open a connection to the local server: {err}");
                    *open_failed = true;
                }
                Err(_) => (),
            }
        }
    }
}

/// Joins the thread of an embedded server that finished, and logs why it stopped when it failed.
pub(crate) fn join_local_server(handle: std::thread::JoinHandle<Result<(), String>>) {
    match handle.join() {
        Ok(Ok(())) => (),
        Ok(Err(err)) => error!("Local server stopped on an error: {err}"),
        Err(_) => error!("Local server thread panicked"),
    }
}

/// Waits for the server thread to stop. Gives the handle back when it did not stop in time.
fn wait_for_local_server(
    handle: std::thread::JoinHandle<Result<(), String>>,
    timeout: Duration,
) -> Option<std::thread::JoinHandle<Result<(), String>>> {
    let deadline = Instant::now() + timeout;
    while !handle.is_finished() {
        if Instant::now() >= deadline {
            warn!("Local server did not stop within {timeout:?}, keeping its handle");
            return Some(handle);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    join_local_server(handle);
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use bevy_renet::netcode::NetcodeClientTransport;

    fn has_connection(app: &App) -> bool {
        app.world().get_resource::<RenetClient>().is_some()
            || app
                .world()
                .get_resource::<NetcodeClientTransport>()
                .is_some()
    }

    #[test]
    fn terminating_a_session_removes_the_connection_and_resets_the_target() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(RenetClient::new(shared::get_shared_renet_config()))
            .insert_resource(TargetServer {
                address: Some("127.0.0.1:9".parse().unwrap()),
                username: Some("Tester".into()),
                session_token: Some(4),
                state: TargetServerState::ConnectionEstablished,
            })
            .init_resource::<UnacknowledgedInputs>()
            .init_resource::<PlayerTickInputsBuffer>();
        assert!(has_connection(&app));
        app.world_mut()
            .run_system_once(terminate_server_connection)
            .unwrap();
        app.update();
        assert!(!has_connection(&app));
        let target = app.world().resource::<TargetServer>();
        assert!(target.address.is_none() && target.username.is_none());
        assert!(target.session_token.is_none());
        assert_eq!(target.state, TargetServerState::Initial);
    }

    #[test]
    fn a_quit_never_waits_again_as_the_app_exits() {
        let (release, wait) = std::sync::mpsc::channel::<()>();
        let parked = std::thread::spawn(move || {
            let _ = wait.recv();
            Ok(())
        });
        let mut app = App::new();
        app.insert_resource(LocalServerHandle(Some(parked)))
            .insert_resource(ExitSent)
            .insert_resource(Quitting {
                since: Instant::now(),
            })
            .insert_resource(TargetServer {
                address: None,
                username: None,
                session_token: None,
                state: TargetServerState::Initial,
            });
        let start = Instant::now();
        app.world_mut()
            .run_system_once(close_session_on_app_exit)
            .unwrap();
        assert!(
            start.elapsed() < STOP_TIMEOUT / 2,
            "waited {:?}",
            start.elapsed()
        );
        assert!(app.world().resource::<LocalServerHandle>().0.is_some());
        release.send(()).unwrap();
    }
}
