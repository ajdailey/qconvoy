//! The INFO lines that mark a transfer starting or resuming, shared by the
//! sender and the receiver. A name passes through [`escape`] first.

use std::net::SocketAddr;

use log::info;
use qconvoy_proto::id::MessageId;
use qconvoy_proto::limits::chunk_count;

use crate::escape::escape;

/// Logs `<peer>: <verb> <id> <name> (<size> bytes)`.
pub(crate) fn start(peer: SocketAddr, verb: &str, id: MessageId, name: &[u8], size: u64) {
    info!("{}", start_line(peer, verb, id, name, size));
}

/// Logs `<peer>: resuming <id> at chunk <first> of <count>` when `first` is
/// past the start.
pub(crate) fn resume(peer: SocketAddr, id: MessageId, first: u64, size: u64) {
    if first > 0 {
        info!("{}", resume_line(peer, id, first, size));
    }
}

fn start_line(peer: SocketAddr, verb: &str, id: MessageId, name: &[u8], size: u64) -> String {
    format!("{peer}: {verb} {id} {} ({size} bytes)", escape(name))
}

fn resume_line(peer: SocketAddr, id: MessageId, first: u64, size: u64) -> String {
    format!(
        "{peer}: resuming {id} at chunk {first} of {}",
        chunk_count(size)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_peer_name_is_escaped_and_a_resume_names_its_position() {
        let peer: SocketAddr = "192.0.2.1:7655".parse().expect("addr");
        let id = MessageId([7; 16]);
        let line = start_line(peer, "receiving", id, b"a\nINFO forged\\x", 5);
        assert_eq!(
            line,
            format!("192.0.2.1:7655: receiving {id} a\\u{{a}}INFO forged\\\\x (5 bytes)")
        );
        let size = 3 * qconvoy_proto::limits::CHUNK_SIZE + 1;
        assert_eq!(
            resume_line(peer, id, 2, size),
            format!("192.0.2.1:7655: resuming {id} at chunk 2 of 4")
        );
    }
}
