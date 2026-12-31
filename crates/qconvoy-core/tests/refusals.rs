//! Sender outcomes for refusals, a retry bound, an unreachable receiver, a
//! peer that is not a QConvoy receiver and corrupt receiver records, and
//! the operator text for each session end.

#![allow(clippy::unwrap_used, clippy::disallowed_methods)]

mod common;

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use common::*;
use qconvoy_core::cancel::CancelToken;
use qconvoy_core::clock::{new_id, now_ms};
use qconvoy_core::receiver::ReceiverSettings;
use qconvoy_core::records::{LandedEntry, Records};
use qconvoy_core::sender::{
    Attempt, Item, ItemOutcome, Link, SendEvent, SenderSettings, describe_code, describe_end, send,
    send_with_clock,
};
use qconvoy_core::workers::Workers;
use qconvoy_proto::deadline::DeadlineKind;
use qconvoy_proto::id::MessageId;
use qconvoy_proto::preamble::{VersionRange, parse_sender_preamble, receiver_preamble};
use qconvoy_proto::reason::{Reason, ReasonCode};
use qconvoy_proto::sender::{Failure, Outcome, SessionEnd};

fn run(settings: SenderSettings, items: Vec<Item>) -> (Vec<ItemOutcome>, Events) {
    let events = Events::default();
    let ev = events.clone();
    let workers = Workers::new();
    let out = send(
        settings,
        psk(),
        items,
        &workers,
        Arc::new(move |e| ev.0.lock().unwrap().push(e)),
    )
    .unwrap();
    workers.close(Duration::from_secs(10)).unwrap();
    (out, events)
}

fn failed(o: &ItemOutcome) -> &str {
    match o {
        ItemOutcome::Failed(text) => text,
        other => panic!("not failed: {other:?}"),
    }
}

fn retries(events: &Events) -> usize {
    retried_connected(events).len()
}

/// For each retry, whether its session stayed established.
fn retried_connected(events: &Events) -> Vec<bool> {
    let events = events.0.lock().unwrap();
    events
        .iter()
        .filter_map(|e| match e {
            SendEvent::Retrying { connected, .. } => Some(*connected),
            _ => None,
        })
        .collect()
}

/// The waits before the retries so far.
fn waits(events: &Events) -> Duration {
    let events = events.0.lock().unwrap();
    let wait = |e: &SendEvent| match e {
        SendEvent::Retrying { wait, .. } => Some(*wait),
        _ => None,
    };
    events.iter().filter_map(wait).sum()
}

fn receiver(dir: &std::path::Path, edit: impl FnOnce(&mut ReceiverSettings)) -> Rx {
    let mut s = ReceiverSettings::new("127.0.0.1:0".parse().unwrap(), dir.join("in"));
    s.staging_dir = dir.join("in.staging");
    edit(&mut s);
    start_with(s, psk())
}

/// A listener that answers one sender preamble with `reply`.
fn fake_peer(reply: fn(&[u8; 8]) -> Vec<u8>) -> (SocketAddr, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let mut pre = [0u8; 8];
        s.read_exact(&mut pre).unwrap();
        s.write_all(&reply(&pre)).unwrap();
        // Close after the sender does, so no reset discards the reply.
        let _ = s.read_to_end(&mut Vec::new());
    });
    (addr, handle)
}

#[test]
fn a_file_over_the_receiver_limit_fails_without_a_retry() {
    let _watchdog = watchdog("a_file_over_the_receiver_limit_fails_without_a_retry");
    let dir = TempDir::new("too-large");
    let rx = receiver(dir.path(), |s| s.max_file_size = 4);
    let a = dir.path().join("a.bin");
    std::fs::write(&a, b"0123456789").unwrap();
    let (out, events) = run(sender_settings(rx.addr), vec![item(&a, "a.bin")]);
    let text = failed(&out[0]);
    assert!(
        text.contains("refused: the file is larger than the receiver accepts (TOO_LARGE)"),
        "{text}"
    );
    assert!(text.contains(&rx.addr.to_string()), "{text}");
    assert_eq!(retries(&events), 0);
    assert_eq!(std::fs::read_dir(&rx.landing).unwrap().count(), 0);
    rx.stop();
}

#[test]
fn a_retryable_refusal_gives_up_at_the_retry_bound() {
    let _watchdog = watchdog("a_retryable_refusal_gives_up_at_the_retry_bound");
    let dir = TempDir::new("give-up");
    let rx = receiver(dir.path(), |s| s.max_landed_records = 1);
    let a = dir.path().join("a.txt");
    let b = dir.path().join("b.txt");
    std::fs::write(&a, b"a").unwrap();
    std::fs::write(&b, b"b").unwrap();
    let mut settings = sender_settings(rx.addr);
    // The first backoff is 1 s, so one retry fits and the second does not.
    settings.retry_for = Duration::from_millis(1500);
    // The clock moves by each wait the sender announces and no more, so a busy
    // computer cannot use up the limit.
    let events = Events::default();
    let (start, seen, ev) = (Instant::now(), events.clone(), events.clone());
    let workers = Workers::new();
    let out = send_with_clock(
        settings,
        psk(),
        vec![item(&a, "a.txt"), item(&b, "b.txt")],
        &workers,
        Arc::new(move |e| ev.0.lock().unwrap().push(e)),
        Arc::new(move || start + waits(&seen)),
    )
    .unwrap();
    assert!(start.elapsed() >= waits(&events), "a wait was cut short");
    workers.close(Duration::from_secs(10)).unwrap();
    assert_eq!(landed_name(&out[0]), "a.txt");
    let text = failed(&out[1]);
    // The second retry would start past the limit, so the item stops after one.
    let spent: f64 = text
        .strip_prefix("gave up after ")
        .and_then(|t| t.split_once("s without progress; "))
        .map(|(n, _)| n.parse().unwrap())
        .unwrap();
    assert!(spent >= 1.0, "{text}");
    assert!(
        text.contains("; the next retry would pass the 1.5s retry limit: "),
        "{text}"
    );
    assert!(
        text.ends_with(
            ": the receiver keeps as many landed-file records as it allows (LANDED_RECORDS_FULL)"
        ),
        "{text}"
    );
    // A NAK leaves the session established.
    assert_eq!(retried_connected(&events), [true]);
    rx.stop();
}

#[test]
fn an_unreachable_receiver_is_reported_with_its_address() {
    let free = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = free.local_addr().unwrap();
    drop(free);
    let dir = TempDir::new("unreachable");
    let a = dir.path().join("a.txt");
    std::fs::write(&a, b"a").unwrap();
    let mut settings = sender_settings(addr);
    settings.retry_for = Duration::ZERO;
    let (out, _) = run(settings, vec![item(&a, "a.txt")]);
    let text = failed(&out[0]);
    // The elapsed time varies: Windows retries a refused connect for about 2 s.
    assert!(text.starts_with("gave up after "), "{text}");
    assert!(
        text.contains(&format!(
            "s without progress; the next retry would pass the 0.0s retry limit: could not connect to {addr} ("
        )),
        "{text}"
    );
}

#[test]
fn a_peer_that_is_not_a_receiver_fails_without_a_retry() {
    let (addr, server) = fake_peer(|_| b"HTTP/1.1 400 Bad Request\r\n\r\n".to_vec());
    let dir = TempDir::new("bad-peer");
    let a = dir.path().join("a.txt");
    std::fs::write(&a, b"a").unwrap();
    let (out, events) = run(sender_settings(addr), vec![item(&a, "a.txt")]);
    server.join().unwrap();
    let text = failed(&out[0]);
    assert!(text.contains("not a QConvoy receiver"), "{text}");
    assert_eq!(retries(&events), 0);
}

#[test]
fn a_receiver_without_a_common_version_names_both_ranges() {
    let (addr, server) = fake_peer(|pre| {
        let theirs = parse_sender_preamble(pre).unwrap();
        let ours = VersionRange {
            lowest: 9,
            highest: 9,
        };
        receiver_preamble(theirs, ours).0.to_vec()
    });
    let dir = TempDir::new("version");
    let a = dir.path().join("a.txt");
    std::fs::write(&a, b"a").unwrap();
    let (out, events) = run(sender_settings(addr), vec![item(&a, "a.txt")]);
    server.join().unwrap();
    let text = failed(&out[0]);
    assert!(
        text.contains("no common protocol version (receiver 9-9, sender 1-1)"),
        "{text}"
    );
    assert_eq!(retries(&events), 0);
}

// A damaged landed log refuses the ids of its hour that it does not hold,
// since one of them may be the damaged entry.
#[test]
fn an_id_of_a_damaged_landed_log_is_refused_as_a_conflict() {
    let _watchdog = watchdog("an_id_of_a_damaged_landed_log_is_refused_as_a_conflict");
    let dir = TempDir::new("corrupt-landed");
    let a = dir.path().join("a.txt");
    std::fs::write(&a, b"a").unwrap();
    let id = new_id().unwrap();
    let staging = dir.path().join("in.staging");
    {
        let records = Records::open(&staging, 1000).unwrap();
        for n in 1..=2 {
            let other = MessageId::new_v7(id.unix_ms(), [n; 10]);
            let e = LandedEntry {
                id: other,
                size: 1,
                landed_name: format!("{n}.txt"),
                landed_ms: now_ms(),
            };
            records.put_landed(&e, &[0; 32]).unwrap();
        }
    }
    let log = std::fs::read_dir(staging.join("records/landed"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let mut bytes = std::fs::read(&log).unwrap();
    bytes[20] ^= 1;
    std::fs::write(&log, bytes).unwrap();
    let rx = receiver(dir.path(), |_| {});
    let workers = Workers::new();
    let token = CancelToken::new();
    let mut link = Link::connect(&rx.addr.to_string(), &psk(), &token).unwrap();
    let got = link.deliver(id, &item(&a, "a.txt"), &workers, &token, &|_, _| {});
    let conflict = Attempt::Done(Outcome::Failed(Failure::Refused(Reason::IdConflict.into())));
    assert_eq!(got, conflict);
    link.close();
    workers.close(Duration::from_secs(5)).unwrap();
    assert_eq!(std::fs::read_dir(&rx.landing).unwrap().count(), 0);
    rx.stop();
}

#[test]
fn a_corrupt_resume_record_is_discarded_and_the_file_sent_from_the_start() {
    let _watchdog =
        watchdog("a_corrupt_resume_record_is_discarded_and_the_file_sent_from_the_start");
    // On a failure the debug log names the side that ended the session.
    log_to_stderr();
    let dir = TempDir::new("corrupt-resume");
    let rx = receiver(dir.path(), |_| {});
    let a = dir.path().join("a.bin");
    generate(&a, 3 * MIB, 5);
    let id = new_id().unwrap();
    let resume = rx.staging.join("records").join("resume");
    std::fs::create_dir_all(&resume).unwrap();
    let record = resume.join(id.to_string());
    std::fs::write(&record, b"garbage").unwrap();
    let workers = Workers::new();
    let token = CancelToken::new();
    let mut link = Link::connect(&rx.addr.to_string(), &psk(), &token).unwrap();
    let first = std::cell::Cell::new(u64::MAX);
    let progress = |_: u64, f: u64| first.set(f);
    let got = link.deliver(id, &item(&a, "a.bin"), &workers, &token, &progress);
    assert!(
        matches!(got, Attempt::Done(Outcome::Landed { .. })),
        "{got:?}, session end {:?}",
        link.end()
    );
    assert_eq!(first.get(), 0, "sent from the first chunk");
    link.close();
    workers.close(Duration::from_secs(5)).unwrap();
    assert_eq!(hash_of(&a), hash_of(&rx.landing.join("a.bin")));
    assert!(!record.exists());
    rx.stop();
}

#[test]
fn a_canceled_connect_is_not_retried() {
    // The listener's backlog completes the connection; nothing answers.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let token = CancelToken::new();
    token.cancel();
    let err = Link::connect(&addr.to_string(), &psk(), &token)
        .err()
        .unwrap();
    assert!(!err.retry);
    assert_eq!(err.text, format!("{addr}: canceled"));
}

#[test]
fn each_session_end_has_operator_text() {
    let ends = [
        (SessionEnd::Closed, "closed"),
        (
            SessionEnd::Refused(Reason::ShuttingDown.into()),
            "refused: the receiver is stopping (SHUTTING_DOWN)",
        ),
        (
            SessionEnd::Sent(Reason::MalformedFrame),
            "the receiver sent a message this sender could not read (MALFORMED_FRAME)",
        ),
        (
            SessionEnd::Refused(Reason::AuthFailed.into()),
            "refused: the receiver holds a different key (AUTH_FAILED)",
        ),
        (
            SessionEnd::Refused(Reason::ClockSkew.into()),
            "refused: this computer's clock and the receiver's differ by more than 10 minutes \
             (CLOCK_SKEW)",
        ),
        (SessionEnd::AuthFailed, "the receiver holds a different key"),
        (SessionEnd::Lost, "connection lost"),
        (
            SessionEnd::TimedOut(DeadlineKind::Welcome),
            "timed out waiting for the receiver to accept the connection",
        ),
    ];
    for (end, text) in ends {
        assert_eq!(describe_end(&end), text);
    }
    assert_eq!(describe_code(ReasonCode(0xee)), "unknown reason 0xee");
}

#[test]
fn a_cancel_during_the_retry_wait_ends_the_item_as_canceled() {
    let free = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = free.local_addr().unwrap();
    drop(free);
    let dir = TempDir::new("cancel-wait");
    let a = dir.path().join("a.txt");
    std::fs::write(&a, b"a").unwrap();
    let workers = Workers::new();
    let w = workers.clone();
    let events = Events::default();
    let ev = events.clone();
    let out = send(
        sender_settings(addr),
        psk(),
        vec![item(&a, "a.txt")],
        &workers,
        Arc::new(move |e| {
            if matches!(e, SendEvent::Retrying { .. }) {
                w.token().cancel();
            }
            ev.0.lock().unwrap().push(e);
        }),
    )
    .unwrap();
    workers.close(Duration::from_secs(10)).unwrap();
    assert_eq!(out, vec![ItemOutcome::Canceled]);
    assert_eq!(retried_connected(&events), [false]);
}
