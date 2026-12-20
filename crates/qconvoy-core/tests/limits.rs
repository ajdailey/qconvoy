//! Receiver limits: the connection cap and the handshake caps for admitted
//! connections and their WARN lines, the handshake deadline, the WARN lines
//! for failed admissions and a landed name with no free collision suffix.

#![allow(clippy::unwrap_used)]

mod common;

use std::io::{Read, Write};
#[cfg(not(target_os = "macos"))]
use std::net::IpAddr;
use std::net::{SocketAddr, TcpStream};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use common::*;
use qconvoy_core::cancel::CancelToken;
use qconvoy_core::clock::new_id;
#[cfg(not(target_os = "macos"))]
use qconvoy_core::receiver::ReceiverSettings;
use qconvoy_core::receiver::{FAILURE_WARNS, MAX_HANDSHAKES_PER_SOURCE};
use qconvoy_core::sender::{Attempt, Link};
use qconvoy_core::workers::Workers;
use qconvoy_proto::deadline::{Deadline, DeadlineKind};
use qconvoy_proto::key::Psk;
#[cfg(not(target_os = "macos"))]
use qconvoy_proto::limits::EXTRA_CONNECTIONS;
use qconvoy_proto::names::candidate;
#[cfg(not(target_os = "macos"))]
use qconvoy_proto::preamble::{SUPPORTED, sender_preamble};
use qconvoy_proto::reason::Reason;
use qconvoy_proto::sender::Outcome;

/// Collision suffixes the receiver tries, from `landing.rs`.
const MAX_CANDIDATES: u64 = 10_000;

/// 40 bytes that do not start with the preamble magic.
const GARBAGE: [u8; 40] = *b"NOTQCVY!................................";

/// One read: 0 when the receiver closed the connection. A timeout fails.
fn read_once(s: &mut TcpStream) -> usize {
    let mut buf = [0u8; 8];
    match s.read(&mut buf) {
        // Windows can report the close as a reset.
        Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => 0,
        other => other.unwrap(),
    }
}

/// A connection from `from`, a loopback address, that has sent a valid
/// first flight.
#[cfg(not(target_os = "macos"))]
fn admitted_from(from: &str, to: SocketAddr) -> TcpStream {
    let from: IpAddr = from.parse().unwrap();
    let socket = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, None).unwrap();
    socket.bind(&SocketAddr::new(from, 0).into()).unwrap();
    socket.connect(&to.into()).unwrap();
    let mut s: TcpStream = socket.into();
    s.write_all(&first_flight(&psk(), &sender_preamble(SUPPORTED)))
        .unwrap();
    s
}

fn sessions_running(rx: &Rx) -> usize {
    rx.workers
        .running()
        .iter()
        .filter(|n| n.starts_with("session-"))
        .count()
}

/// The captured lines that start with `WARN <peer>: <what>`.
fn warns(logs: &Mutex<Vec<String>>, peer: SocketAddr, what: &str) -> usize {
    let prefix = format!("WARN {peer}: {what}");
    logs.lock()
        .unwrap()
        .iter()
        .filter(|l| l.starts_with(&prefix))
        .count()
}

/// Asserts `s` is closed at accept: no reply, well before the handshake deadline.
fn closed_at_accept(s: &mut TcpStream) {
    let start = Instant::now();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    assert_eq!(read_once(s), 0, "closed without a reply");
    assert!(start.elapsed() < Duration::from_secs(5), "closed at accept");
}

/// 127.0.0.2 to 127.0.0.4 hold the connections, within the per-source cap;
/// macOS configures 127.0.0.1 only.
#[cfg(not(target_os = "macos"))]
#[test]
fn past_the_connection_cap_a_connection_is_closed_without_a_reply() {
    let _watchdog = watchdog("past_the_connection_cap_a_connection_is_closed_without_a_reply");
    let dir = TempDir::new("conn-cap");
    let mut s = ReceiverSettings::new("127.0.0.1:0".parse().unwrap(), dir.path().join("in"));
    s.staging_dir = dir.path().join("in.staging");
    s.sessions = 1;
    let rx = start_with(s, psk());
    let held: Vec<TcpStream> = (0..=EXTRA_CONNECTIONS)
        .map(|i| {
            let from = format!("127.0.0.{}", 2 + i / MAX_HANDSHAKES_PER_SOURCE);
            admitted_from(&from, rx.addr)
        })
        .collect();
    // Each held connection is counted once its session starts.
    assert!(wait_until(Duration::from_secs(10), || sessions_running(
        &rx
    ) == held.len()));
    let mut extra = admitted_connection(rx.addr, &psk());
    closed_at_accept(&mut extra);
    drop(held);
    rx.stop();
}

#[test]
fn past_the_per_source_handshake_cap_a_connection_is_closed_at_accept_with_one_warn() {
    let _watchdog = watchdog(
        "past_the_per_source_handshake_cap_a_connection_is_closed_at_accept_with_one_warn",
    );
    let logs = capture_logs();
    let dir = TempDir::new("source-cap");
    let rx = start_receiver(dir.path(), psk());
    let held: Vec<TcpStream> = (0..MAX_HANDSHAKES_PER_SOURCE)
        .map(|_| admitted_connection(rx.addr, &psk()))
        .collect();
    assert!(wait_until(Duration::from_secs(10), || sessions_running(
        &rx
    ) == held.len()));
    let mut peers = Vec::new();
    for _ in 0..3 {
        let mut extra = admitted_connection(rx.addr, &psk());
        peers.push(extra.local_addr().unwrap());
        closed_at_accept(&mut extra);
    }
    assert_eq!(
        sessions_running(&rx),
        held.len(),
        "no thread for a refused connection"
    );
    let what =
        format!("closed at accept: handshake limit {MAX_HANDSHAKES_PER_SOURCE} per source reached");
    let lines: usize = peers.iter().map(|p| warns(logs, *p, &what)).sum();
    assert_eq!(lines, 1, "one WARN for the burst");
    drop(held);
    rx.stop();
}

#[test]
fn failed_admissions_log_one_warn_each_up_to_the_rate() {
    let _watchdog = watchdog("failed_admissions_log_one_warn_each_up_to_the_rate");
    let logs = capture_logs();
    let dir = TempDir::new("auth-warn");
    let rx = start_receiver(dir.path(), psk());
    let token = CancelToken::new();
    let wrong = Psk::from_bytes([7; 32]);
    let tries = FAILURE_WARNS as usize + 2;
    for _ in 0..tries {
        assert!(Link::connect(&rx.addr.to_string(), &wrong, &token).is_err());
    }
    let auth = || {
        logs.lock()
            .unwrap()
            .iter()
            .filter(|l| {
                l.starts_with("WARN 127.0.0.1:")
                    && l.ends_with(": not admitted: the sender holds a different key (AUTH_FAILED)")
            })
            .count()
    };
    // Each line is written after the refusal the sender reads.
    assert!(wait_until(Duration::from_secs(10), || auth() == FAILURE_WARNS as usize));
    assert_eq!(sessions_running(&rx), 0, "no thread for a refused block");
    assert_eq!(
        auth(),
        FAILURE_WARNS as usize,
        "lines past the rate are counted, not logged"
    );
    let mut garbage = TcpStream::connect(rx.addr).unwrap();
    let peer = garbage.local_addr().unwrap();
    garbage.write_all(&GARBAGE).unwrap();
    garbage
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    assert_eq!(read_once(&mut garbage), 0, "closed without a reply");
    assert_eq!(warns(logs, peer, "not admitted"), 0, "past the rate");
    rx.stop();
}

#[test]
fn a_malformed_preamble_logs_its_cause() {
    let _watchdog = watchdog("a_malformed_preamble_logs_its_cause");
    let logs = capture_logs();
    let dir = TempDir::new("bad-preamble");
    let rx = start_receiver(dir.path(), psk());
    let mut garbage = TcpStream::connect(rx.addr).unwrap();
    let peer = garbage.local_addr().unwrap();
    garbage.write_all(&GARBAGE).unwrap();
    garbage
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    assert_eq!(read_once(&mut garbage), 0, "closed without a reply");
    assert!(wait_until(Duration::from_secs(10), || warns(
        logs,
        peer,
        "not admitted: not a QConvoy sender"
    ) == 1));
    rx.stop();
}

#[test]
fn an_admitted_connection_that_stops_is_refused_timeout_at_the_handshake_deadline() {
    let _watchdog =
        watchdog("an_admitted_connection_that_stops_is_refused_timeout_at_the_handshake_deadline");
    let logs = capture_logs();
    let dir = TempDir::new("stalled");
    let rx = start_receiver(dir.path(), psk());
    let limit = Deadline::new(DeadlineKind::Handshake, 0).after;
    let start = Instant::now();
    let mut stalled = admitted_connection(rx.addr, &psk());
    stalled
        .set_read_timeout(Some(limit + Duration::from_secs(10)))
        .unwrap();
    let mut got = Vec::new();
    stalled.read_to_end(&mut got).unwrap();
    let waited = start.elapsed();
    assert!(waited >= limit, "closed after {waited:?}, before {limit:?}");
    assert_eq!(&got[..8], b"QCVY\x01\x00\x01\x01", "receiver preamble");
    assert_eq!(&got[8..], [0, 0, Reason::Timeout.code()], "TIMEOUT");
    let peer = stalled.local_addr().unwrap();
    assert!(wait_until(Duration::from_secs(10), || warns(
        logs,
        peer,
        "handshake failed: the sender did not answer in time (TIMEOUT)"
    ) == 1));
    rx.stop();
}

#[test]
fn a_name_with_no_free_suffix_is_retried_and_resumes_once_one_is_free() {
    let _watchdog = watchdog("a_name_with_no_free_suffix_is_retried_and_resumes_once_one_is_free");
    let dir = TempDir::new("no-name");
    let rx = start_receiver(dir.path(), psk());
    for n in 0..=MAX_CANDIDATES {
        std::fs::write(rx.landing.join(candidate("a.txt", n)), b"").unwrap();
    }
    let a = dir.path().join("a.txt");
    std::fs::write(&a, b"payload").unwrap();
    let id = new_id().unwrap();
    let workers = Workers::new();
    let token = CancelToken::new();
    let mut link = Link::connect(&rx.addr.to_string(), &psk(), &token).unwrap();
    let got = link.deliver(id, &item(&a, "a.txt"), &workers, &token, &|_, _| {});
    let retry = Attempt::Done(Outcome::Retry(Some(Reason::LandingFailed.into())));
    assert_eq!(got, retry);
    let freed = candidate("a.txt", 7);
    std::fs::remove_file(rx.landing.join(&freed)).unwrap();
    let mut link = Link::connect(&rx.addr.to_string(), &psk(), &token).unwrap();
    let first = std::cell::Cell::new(u64::MAX);
    let progress = |_: u64, f: u64| first.set(f);
    let got = link.deliver(id, &item(&a, "a.txt"), &workers, &token, &progress);
    assert_eq!(got, landed(&freed, false, b"payload"));
    assert_eq!(first.get(), 1, "the staged chunk is kept for the resume");
    link.close();
    workers.close(Duration::from_secs(5)).unwrap();
    assert_eq!(std::fs::read(rx.landing.join(&freed)).unwrap(), b"payload");
    rx.stop();
}
