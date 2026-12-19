use bevy::prelude::*;
use bevy_renet::renet::{ClientId, RenetServer};
use shared::{
    get_customized_client_to_server_channels,
    messages::{ClientToServerMessage, ServerToClientMessage},
    utils::format_bytes,
    ChannelResolvableExt,
};

pub trait SendGameMessageExtension {
    fn send_game_message(&mut self, client_id: ClientId, message: ServerToClientMessage);
    fn broadcast_game_message(&mut self, message: ServerToClientMessage);
    fn receive_game_message(
        &mut self,
        client_id: ClientId,
    ) -> Option<Result<ClientToServerMessage, Box<bincode::ErrorKind>>>;
    fn receive_game_message_by_channel(
        &mut self,
        client_id: ClientId,
        channel: u8,
    ) -> Option<Result<ClientToServerMessage, Box<bincode::ErrorKind>>>;
}

/// Messages above this size are logged when sent: 10 KiB.
const LARGE_MESSAGE_SIZE: u64 = 10 * 1024;

impl SendGameMessageExtension for RenetServer {
    fn send_game_message(&mut self, client_id: ClientId, message: ServerToClientMessage) {
        // a bot has no connection: what is sent to a player reaches no one
        if crate::solo::bots::is_bot(client_id) {
            return;
        }
        let channel = message.get_channel_id();
        let mob = crate::solo::perf::is_mob_message(&message);
        let payload = shared::game_message_to_payload(message);
        let size = payload.len() as u64;
        if mob {
            crate::solo::perf::count_mob_message(size, channel == shared::STC_SNAPSHOT_CHANNEL);
        }
        if size > LARGE_MESSAGE_SIZE {
            info!("Sending game message of size: {}", format_bytes(size));
        }
        self.send_message(client_id, channel, payload);
    }

    fn broadcast_game_message(&mut self, message: ServerToClientMessage) {
        let channel = message.get_channel_id();
        let payload = shared::game_message_to_payload(message);
        let size = payload.len() as u64;
        if size > LARGE_MESSAGE_SIZE {
            info!("Broadcasting game message of size: {}", format_bytes(size));
        }
        self.broadcast_message(channel, payload);
    }

    fn receive_game_message_by_channel(
        &mut self,
        client_id: ClientId,
        channel: u8,
    ) -> Option<Result<ClientToServerMessage, Box<bincode::ErrorKind>>> {
        let payload = self.receive_message(client_id, channel)?;
        let message = shared::payload_to_game_message_limited::<ClientToServerMessage>(
            &payload,
            shared::MAX_CLIENT_MESSAGE_SIZE,
        );
        if let Err(err) = &message {
            warn!("Error deserializing message: {:?}", err);
        }
        Some(message)
    }

    fn receive_game_message(
        &mut self,
        client_id: ClientId,
    ) -> Option<Result<ClientToServerMessage, Box<bincode::ErrorKind>>> {
        get_customized_client_to_server_channels()
            .into_iter()
            .find_map(|channel| self.receive_game_message_by_channel(client_id, channel.channel_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::solo_player::solo_player_id;
    use crate::network::SendGameMessageExtension as ClientExtension;

    #[test]
    fn the_solo_player_receives_an_auth_challenge() {
        let id = solo_player_id();
        let mut server = RenetServer::new(shared::get_shared_renet_config());
        let mut client = server.new_local_client(id);
        server.send_game_message(
            id,
            ServerToClientMessage::AuthChallenge {
                nonce: [7; 32],
                server_key: [9; 32],
                hub: None,
            },
        );
        server.process_local_client(id, &mut client).unwrap();
        let received =
            ClientExtension::receive_game_message_by_channel(&mut client, shared::STC_AUTH_CHANNEL)
                .expect("the server sent a message")
                .expect("the challenge deserializes");
        assert!(matches!(
            received,
            ServerToClientMessage::AuthChallenge { .. }
        ));
    }
}
