//! The INFO line for each session a receiver stop ends.

use std::net::SocketAddr;

use log::info;
use qconvoy_proto::id::MessageId;

use super::registry::SessionNo;

/// Logs `<peer>: stop ended session <no>: <n> files landed, mid-transfer <id>`,
/// or `idle` in place of the id.
pub(super) fn ended(peer: SocketAddr, no: SessionNo, landed: u64, mid: Option<MessageId>) {
    info!("{}", line(peer, no, landed, mid));
}

fn line(peer: SocketAddr, no: SessionNo, landed: u64, mid: Option<MessageId>) -> String {
    let state = mid.map_or_else(|| "idle".to_string(), |id| format!("mid-transfer {id}"));
    format!("{peer}: stop ended session {no}: {landed} files landed, {state}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_names_the_peer_the_count_and_the_file_in_flight() {
        let peer: SocketAddr = "192.0.2.1:50000".parse().expect("addr");
        let id = MessageId([7; 16]);
        assert_eq!(
            line(peer, 3, 2, Some(id)),
            format!("192.0.2.1:50000: stop ended session 3: 2 files landed, mid-transfer {id}")
        );
        assert_eq!(
            line(peer, 4, 0, None),
            "192.0.2.1:50000: stop ended session 4: 0 files landed, idle"
        );
    }
}
