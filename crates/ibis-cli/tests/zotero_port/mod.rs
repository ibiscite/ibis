use ibis_sources::zotero_source::DEFAULT_PORT;
use socket2::{Domain, Socket, Type};
use std::net::{Ipv4Addr, SocketAddr};

/// Hold Zotero's port without listening, so no running Zotero can answer.
pub fn hold_closed() -> Option<Socket> {
    let socket = Socket::new(Domain::IPV4, Type::STREAM, None).ok()?;
    socket
        .bind(&SocketAddr::from((Ipv4Addr::LOCALHOST, DEFAULT_PORT)).into())
        .ok()?;
    Some(socket)
}
