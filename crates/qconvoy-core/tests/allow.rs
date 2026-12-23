//! The receiver's allow list at accept: a connection from outside it is
//! closed with no reply and no session, logged within the failure rate; one
//! from inside it is admitted.

#![allow(clippy::unwrap_used)]

mod common;

use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use common::*;
use qconvoy_core::allow::AllowList;
use qconvoy_core::cancel::CancelToken;
use qconvoy_core::receiver::{FAILURE_WARNS, MAX_HANDSHAKES_PER_SOURCE, ReceiverSettings};
use qconvoy_core::sender::Link;
use qconvoy_proto::preamble::{SUPPORTED, sender_preamble};

const NOT_ALLOWED: &str = ": not admitted: the address is not in the allow list";

fn receiver(dir: &TempDir, allow: &str) -> Rx {
    let mut s = ReceiverSettings::new("127.0.0.1:0".parse().unwrap(), dir.path().join("in"));
    s.staging_dir = dir.path().join("in.staging");
    s.allow = AllowList::parse(allow).unwrap();
    start_with(s, psk())
}

fn sessions_running(rx: &Rx) -> usize {
    rx.workers
        .running()
        .iter()
        .filter(|n| n.starts_with("session-"))
        .count()
}

#[test]
fn a_connection_from_outside_the_list_is_closed_with_no_reply_and_no_session() {
    let _watchdog =
        watchdog("a_connection_from_outside_the_list_is_closed_with_no_reply_and_no_session");
    let logs = capture_logs();
    let dir = TempDir::new("allow-refused");
    let rx = receiver(&dir, "192.0.2.0/24, 2001:db8::/32");
    // Past the per-source cap and the failure rate, every one held open by
    // this side, each with a first flight that would be admitted.
    let tries = (FAILURE_WARNS as usize).max(MAX_HANDSHAKES_PER_SOURCE) + 4;
    let mut held = Vec::new();
    for _ in 0..tries {
        let mut s = TcpStream::connect(rx.addr).unwrap();
        // The receiver may close before the write lands.
        let _ = s.write_all(&first_flight(&psk(), &sender_preamble(SUPPORTED)));
        // macOS refuses the option on a socket the peer has already reset.
        if let Err(e) = s.set_read_timeout(Some(Duration::from_secs(10))) {
            assert_eq!(e.kind(), ErrorKind::InvalidInput, "{e}");
        }
        let mut buf = [0u8; 8];
        let read = match s.read(&mut buf) {
            // Windows reports the abortive close as either kind (10054, 10053).
            Err(e)
                if matches!(
                    e.kind(),
                    ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted
                ) =>
            {
                0
            }
            other => other.unwrap(),
        };
        assert_eq!(read, 0, "closed without a reply");
        held.push(s);
    }
    assert_eq!(sessions_running(&rx), 0, "no session for a refused address");
    let refused = || {
        logs.lock()
            .unwrap()
            .iter()
            .filter(|l| l.starts_with("WARN 127.0.0.1:") && l.ends_with(NOT_ALLOWED))
            .count()
    };
    assert!(wait_until(Duration::from_secs(10), || refused()
        == FAILURE_WARNS as usize));
    assert_eq!(
        refused(),
        FAILURE_WARNS as usize,
        "lines past the rate are counted, not logged"
    );
    drop(held);
    rx.stop();
}

#[test]
fn a_connection_from_inside_the_list_is_admitted() {
    let _watchdog = watchdog("a_connection_from_inside_the_list_is_admitted");
    let dir = TempDir::new("allow-admitted");
    let rx = receiver(&dir, "192.0.2.1 127.0.0.0/8");
    let token = CancelToken::new();
    let link = Link::connect(&rx.addr.to_string(), &psk(), &token);
    assert!(link.is_ok(), "{:?}", link.err());
    drop(link);
    rx.stop();
}
