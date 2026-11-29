//! Receiver limits: the connection cap, the handshake deadline and a landed
//! name with no free collision suffix.

#![allow(clippy::unwrap_used)]

mod common;

use std::io::Read;
use std::net::TcpStream;
use std::time::{Duration, Instant};

use common::*;
use qconvoy_core::cancel::CancelToken;
use qconvoy_core::clock::new_id;
use qconvoy_core::receiver::ReceiverSettings;
use qconvoy_core::sender::{Attempt, Link};
use qconvoy_core::workers::Workers;
use qconvoy_proto::deadline::{Deadline, DeadlineKind};
use qconvoy_proto::limits::EXTRA_CONNECTIONS;
use qconvoy_proto::names::candidate;
use qconvoy_proto::reason::Reason;
use qconvoy_proto::sender::Outcome;

/// Collision suffixes the receiver tries, from `landing.rs`.
const MAX_CANDIDATES: u64 = 10_000;

/// One read: 0 when the receiver closed the connection. A timeout fails.
fn read_once(s: &mut TcpStream) -> usize {
    let mut buf = [0u8; 8];
    match s.read(&mut buf) {
        // Windows can report the close as a reset.
        Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => 0,
        other => other.unwrap(),
    }
}

#[test]
fn past_the_connection_cap_a_connection_is_closed_without_a_reply() {
    let _watchdog = watchdog("past_the_connection_cap_a_connection_is_closed_without_a_reply");
    let dir = TempDir::new("conn-cap");
    let mut s = ReceiverSettings::new("127.0.0.1:0".parse().unwrap(), dir.path().join("in"));
    s.staging_dir = dir.path().join("in.staging");
    s.sessions = 1;
    let rx = start_with(s, psk());
    let held: Vec<TcpStream> = (0..=EXTRA_CONNECTIONS)
        .map(|_| TcpStream::connect(rx.addr).unwrap())
        .collect();
    // Each held connection is counted once its session starts.
    assert!(wait_until(Duration::from_secs(10), || rx
        .workers
        .running()
        .iter()
        .filter(|n| n.starts_with("session-"))
        .count()
        == held.len()));
    let mut extra = TcpStream::connect(rx.addr).unwrap();
    extra
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    assert_eq!(read_once(&mut extra), 0, "closed before any preamble");
    drop(held);
    rx.stop();
}

#[test]
fn a_connection_that_sends_no_preamble_is_closed_at_the_handshake_deadline() {
    let _watchdog =
        watchdog("a_connection_that_sends_no_preamble_is_closed_at_the_handshake_deadline");
    let dir = TempDir::new("silent");
    let rx = start_receiver(dir.path(), psk());
    let limit = Deadline::new(DeadlineKind::Handshake, 0).after;
    let start = Instant::now();
    let mut silent = TcpStream::connect(rx.addr).unwrap();
    silent
        .set_read_timeout(Some(limit + Duration::from_secs(10)))
        .unwrap();
    assert_eq!(read_once(&mut silent), 0, "closed without a reply");
    let waited = start.elapsed();
    assert!(waited >= limit, "closed after {waited:?}, before {limit:?}");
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
    assert_eq!(
        got,
        Attempt::Done(Outcome::Landed {
            name: freed.clone().into_bytes(),
            earlier: false,
        })
    );
    assert_eq!(first.get(), 1, "the staged chunk is kept for the resume");
    link.close();
    workers.close(Duration::from_secs(5)).unwrap();
    assert_eq!(std::fs::read(rx.landing.join(&freed)).unwrap(), b"payload");
    rx.stop();
}
