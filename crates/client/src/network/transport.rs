//! The transport of the connection to the embedded local server: netcode over a UDP socket on
//! localhost (bevy_renet's `NetcodeClientTransport`).

use web_time::Duration;

use bevy_renet::netcode::ClientAuthentication;

/// The transport of the connection, a resource beside `RenetClient`.
pub type ClientTransport = bevy_renet::netcode::NetcodeClientTransport;

/// Opens the transport of a connection authenticated by `authentication`: a UDP socket to the
/// local server.
pub fn open_transport(
    current_time: Duration,
    authentication: ClientAuthentication,
    _addr: std::net::SocketAddr,
) -> Result<ClientTransport, String> {
    let socket = std::net::UdpSocket::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .map_err(|err| err.to_string())?;
    shared::enlarge_socket_buffers(&socket);
    ClientTransport::new(current_time, authentication, socket).map_err(|err| err.to_string())
}
