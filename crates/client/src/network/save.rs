use crate::network::SendGameMessageExtension;
use crate::state::{GameState, WorldBuilder};
use bevy::prelude::*;
use bevy_renet::RenetClient;

// Send save request to server
pub fn send_save_request_to_server(client: &mut ResMut<RenetClient>) {
    client.send_game_message(shared::messages::ClientToServerMessage::SaveWorldRequest);
    debug!("Save request sent to server.");
}

/// In the world builder, Ctrl+S saves the world and exports its static template.
pub fn save_on_ctrl_s(
    keys: Res<ButtonInput<KeyCode>>,
    builder: Option<Res<WorldBuilder>>,
    client: Option<ResMut<RenetClient>>,
) {
    if !builder.is_some_and(|builder| builder.0.is_some()) {
        return;
    }
    let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    if ctrl && keys.just_pressed(KeyCode::KeyS) {
        if let Some(mut client) = client {
            send_save_request_to_server(&mut client);
        }
    }
}
