//! Receiver and sender stop paths, restart and crash recovery.

// Helper functions and closures outside #[test] bodies.
#![allow(clippy::unwrap_used)]

mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use qconvoy_core::cancel::CancelToken;
use qconvoy_core::clock::new_id;
use qconvoy_core::receiver::{Receiver, ReceiverSettings};
use qconvoy_core::records::{Records, landed_in};
use qconvoy_core::sender::{Attempt, Item, ItemOutcome, Link, SendEvent, send};
use qconvoy_core::workers::Workers;
use qconvoy_proto::limits::SYNC_INTERVAL_CHUNKS;
use qconvoy_proto::reason::Reason;
use qconvoy_proto::sender::{Outcome, SessionEnd};

fn settings(root: &std::path::Path) -> ReceiverSettings {
    let mut s = ReceiverSettings::new("127.0.0.1:0".parse().unwrap(), root.join("in"));
    s.staging_dir = root.join("in.staging");
    s
}

#[test]
fn a_stop_mid_transfer_ends_with_shutting_down_and_a_restart_resumes() {
    let _watchdog = watchdog("a_stop_mid_transfer_ends_with_shutting_down_and_a_restart_resumes");
    let dir = TempDir::new("stop");
    let rx = start_with(settings(dir.path()), psk());
    let src = dir.path().join("s.bin");
    let size = SYNC_BYTES + 8 * MIB;
    generate(&src, size, 3);
    let id = new_id().unwrap();
    let mut raw = Raw::connect(rx.addr, psk());
    raw.offer(id, size, "s.bin");
    raw.send_chunks(&src, 0, SYNC_INTERVAL_CHUNKS + 5).unwrap();
    let record = rx.staging.join("records/resume").join(id.to_string());
    let synced = format!("confirmed={SYNC_INTERVAL_CHUNKS}");
    assert!(wait_until(Duration::from_secs(10), || {
        std::fs::read_to_string(&record).is_ok_and(|t| t.contains(&synced))
    }));
    rx.stop();
    assert_eq!(
        raw.wait_end(Duration::from_secs(5)),
        Some(SessionEnd::Refused(Reason::ShuttingDown.into()))
    );
    drop(raw);

    let rx = start_with(settings(dir.path()), psk());
    let workers = Workers::new();
    let token = CancelToken::new();
    let mut link = Link::connect(&rx.addr.to_string(), &psk(), &token).unwrap();
    let first = std::cell::Cell::new(0);
    let progress = |_: u64, f: u64| first.set(f);
    let got = link.deliver(id, &item(&src, "s.bin"), &workers, &token, &progress);
    assert!(
        matches!(got, Attempt::Done(Outcome::Landed { .. })),
        "{got:?}"
    );
    assert_eq!(first.get(), SYNC_INTERVAL_CHUNKS);
    link.close();
    workers.close(Duration::from_secs(5)).unwrap();
    assert_eq!(hash_of(&src), hash_of(&rx.landing.join("s.bin")));
    rx.stop();
}

// Regression: a resume with every chunk confirmed padded the staging file to
// the chunk boundary, and the padded file landed with a matching hash.
#[test]
fn a_stop_after_the_last_chunk_resumes_without_padding() {
    let _watchdog = watchdog("a_stop_after_the_last_chunk_resumes_without_padding");
    let dir = TempDir::new("stop-last");
    let rx = start_with(settings(dir.path()), psk());
    let src = dir.path().join("s.bin");
    let size = 3 * qconvoy_proto::limits::CHUNK_SIZE + 100;
    generate(&src, size, 4);
    let id = new_id().unwrap();
    let mut raw = Raw::connect(rx.addr, psk());
    raw.offer(id, size, "s.bin");
    raw.send_chunks(&src, 0, 4).unwrap();
    let record = rx.staging.join("records/resume").join(id.to_string());
    assert!(wait_until(Duration::from_secs(10), || {
        std::fs::read_to_string(&record).is_ok_and(|t| t.contains("confirmed=4"))
    }));
    rx.stop();
    drop(raw);

    let rx = start_with(settings(dir.path()), psk());
    let workers = Workers::new();
    let token = CancelToken::new();
    let mut link = Link::connect(&rx.addr.to_string(), &psk(), &token).unwrap();
    let got = link.deliver(id, &item(&src, "s.bin"), &workers, &token, &|_, _| {});
    assert!(
        matches!(got, Attempt::Done(Outcome::Landed { .. })),
        "{got:?}"
    );
    link.close();
    workers.close(Duration::from_secs(5)).unwrap();
    let landed = rx.landing.join("s.bin");
    assert_eq!(std::fs::metadata(&landed).unwrap().len(), size);
    assert_eq!(hash_of(&src), hash_of(&landed));
    rx.stop();
}

#[test]
fn a_stop_logs_each_session_it_ends() {
    let _watchdog = watchdog("a_stop_logs_each_session_it_ends");
    let logs = capture_logs();
    let dir = TempDir::new("stop-log");
    let rx = start_with(settings(dir.path()), psk());
    let small = dir.path().join("a.txt");
    generate(&small, 100, 5);
    let mut idle = Raw::connect(rx.addr, psk());
    idle.offer(new_id().unwrap(), 100, "a.txt");
    idle.send_chunks(&small, 0, 1).unwrap();
    let landed = idle
        .digest(*hash_of(&small).as_bytes(), Duration::from_secs(10))
        .unwrap();
    assert!(matches!(landed, Some(Outcome::Landed { .. })), "{landed:?}");
    let big = dir.path().join("b.bin");
    let size = 4 * qconvoy_proto::limits::CHUNK_SIZE;
    generate(&big, size, 6);
    let id = new_id().unwrap();
    let mut busy = Raw::connect(rx.addr, psk());
    busy.offer(id, size, "b.bin");
    busy.send_chunks(&big, 0, 2).unwrap();
    // Joining the session threads orders their stop lines before this returns.
    rx.stop();
    let lines = logs.lock().unwrap().clone();
    let of = |peer: std::net::SocketAddr| -> Vec<String> {
        let prefix = format!("INFO {peer}: stop ended session ");
        lines
            .iter()
            .filter(|l| l.starts_with(&prefix))
            .cloned()
            .collect()
    };
    assert_eq!(
        of(idle.local),
        [format!(
            "INFO {}: stop ended session 1: 1 files landed, idle",
            idle.local
        )]
    );
    assert_eq!(
        of(busy.local),
        [format!(
            "INFO {}: stop ended session 2: 0 files landed, mid-transfer {id}",
            busy.local
        )]
    );
}

#[test]
fn an_interrupted_landing_is_finished_at_the_next_start() {
    let _watchdog = watchdog("an_interrupted_landing_is_finished_at_the_next_start");
    let dir = TempDir::new("recover");
    let s = settings(dir.path());
    std::fs::create_dir_all(&s.landing_dir).unwrap();
    let records = Records::open(&s.staging_dir, 1000).unwrap();
    // Crash before placement: staging file and landing record present.
    let before = new_id().unwrap();
    plant_intent(&records, before, "a.txt", b"staged");
    // Crash after placement, before the landed record.
    let after = new_id().unwrap();
    plant_intent(&records, after, "b.txt", b"placed");
    std::fs::rename(records.staging_file(after), s.landing_dir.join("b.txt")).unwrap();
    let rx = start_with(s, psk());
    assert_eq!(std::fs::read(rx.landing.join("a.txt")).unwrap(), b"staged");
    assert_eq!(
        landed_in(records.staging_dir(), before)
            .unwrap()
            .unwrap()
            .0
            .landed_name,
        "a.txt"
    );
    assert_eq!(
        landed_in(records.staging_dir(), after)
            .unwrap()
            .unwrap()
            .0
            .landed_name,
        "b.txt"
    );
    assert!(records.intents().is_empty());
    assert!(!records.staging_file(before).exists());
    let received = rx.received.lock().unwrap().clone();
    assert_eq!(received.len(), 2, "{received:?}");
    assert!(received.iter().all(|r| r.peer.is_none()), "{received:?}");
    rx.stop();
}

#[test]
fn a_canceled_send_keeps_its_id_and_the_next_run_resumes() {
    let _watchdog = watchdog("a_canceled_send_keeps_its_id_and_the_next_run_resumes");
    let dir = TempDir::new("cancel");
    let rx = start_with(settings(dir.path()), psk());
    let src = dir.path().join("c.bin");
    generate(&src, 2 * SYNC_BYTES, 4);
    let mut cfg = sender_settings(rx.addr);
    cfg.outbox_dir = Some(dir.path().join("outbox"));
    let items = vec![Item::new(src.clone(), "c.bin".into()).unwrap()];
    let workers = Workers::new();
    let w = workers.clone();
    let stopper = Arc::new(Mutex::new(false));
    let st = Arc::clone(&stopper);
    let outcomes = send(
        cfg.clone(),
        psk(),
        items.clone(),
        &workers,
        Arc::new(move |e| {
            if let SendEvent::Progress { sent, .. } = e
                && sent > SYNC_BYTES + 24 * MIB
                && !*st.lock().unwrap()
            {
                *st.lock().unwrap() = true;
                w.token().cancel();
            }
        }),
    )
    .unwrap();
    workers.close(Duration::from_secs(10)).unwrap();
    assert_eq!(outcomes, vec![ItemOutcome::Canceled]);
    assert_eq!(
        std::fs::read_dir(dir.path().join("outbox"))
            .unwrap()
            .count(),
        1
    );

    let events = Events::default();
    let ev = events.clone();
    let workers = Workers::new();
    let outcomes = send(
        cfg,
        psk(),
        items,
        &workers,
        Arc::new(move |e| ev.0.lock().unwrap().push(e)),
    )
    .unwrap();
    workers.close(Duration::from_secs(10)).unwrap();
    assert_eq!(landed_name(&outcomes[0]), "c.bin");
    assert!(!events.resumed().is_empty(), "second run did not resume");
    events.assert_resumed_cleanly();
    assert_eq!(
        std::fs::read_dir(dir.path().join("outbox"))
            .unwrap()
            .count(),
        0
    );
    assert_eq!(hash_of(&src), hash_of(&rx.landing.join("c.bin")));
    rx.stop();
}

#[test]
fn a_second_receiver_on_one_staging_directory_fails_to_start() {
    let _watchdog = watchdog("a_second_receiver_on_one_staging_directory_fails_to_start");
    let dir = TempDir::new("lock");
    let rx = start_with(settings(dir.path()), psk());
    let second = Receiver::bind(&settings(dir.path()), psk(), Arc::new(|_| {}));
    let err = second.err().unwrap();
    assert!(err.0.contains("in use by another receiver"), "{err}");
    rx.stop();
    let third = Receiver::bind(&settings(dir.path()), psk(), Arc::new(|_| {}));
    assert!(third.is_ok(), "the lock is released at stop");
}

/// A send of one file to a [`Silent`] receiver following `plan`, on its own
/// thread.
struct SilentSend {
    dir: TempDir,
    fake: Silent,
    workers: Workers,
    events: Events,
    run: std::thread::JoinHandle<Vec<ItemOutcome>>,
}

impl SilentSend {
    /// Larger than a chunk, a socket read and the 32 chunks between the
    /// sender's cancel checks.
    const SIZE: u64 = 2 * MIB + 12_345;

    #[allow(
        clippy::disallowed_methods,
        reason = "the send runs on a test thread so the test can cancel it"
    )]
    fn start(tag: &str, plan: &[StopAt]) -> SilentSend {
        let dir = TempDir::new(tag);
        let fake = Silent::start(psk(), plan);
        let src = dir.path().join("u.bin");
        generate(&src, Self::SIZE, 9);
        let mut cfg = sender_settings(fake.addr);
        cfg.outbox_dir = Some(dir.path().join("outbox"));
        let items = vec![item(&src, "u.bin")];
        let (workers, events) = (Workers::new(), Events::default());
        let (w, ev) = (workers.clone(), events.clone());
        let run = std::thread::spawn(move || {
            send(
                cfg,
                psk(),
                items,
                &w,
                Arc::new(move |e| ev.0.lock().unwrap().push(e)),
            )
            .unwrap()
        });
        SilentSend {
            dir,
            fake,
            workers,
            events,
            run,
        }
    }

    /// Cancels the send and returns its one outcome. The send must end
    /// within 5 s and leave no worker, and the outbox must keep the id.
    fn cancel(self) -> (ItemOutcome, Vec<SendEvent>, Silent, TempDir) {
        let start = std::time::Instant::now();
        self.workers.token().cancel();
        let outcomes = self.run.join().unwrap();
        let took = start.elapsed();
        assert!(
            took < Duration::from_secs(5),
            "the send took {took:?} to end"
        );
        self.workers.close(Duration::from_secs(10)).unwrap();
        assert!(self.workers.running().is_empty());
        assert!(self.workers.take_panicked().is_empty());
        let kept = std::fs::read_dir(self.dir.path().join("outbox")).unwrap();
        assert_eq!(kept.count(), 1, "the outbox keeps the id");
        assert_eq!(self.fake.error(), None);
        let events = self.events.0.lock().unwrap().clone();
        let [outcome] = <[ItemOutcome; 1]>::try_from(outcomes).unwrap();
        (outcome, events, self.fake, self.dir)
    }
}

fn retries(events: &[SendEvent]) -> Vec<&str> {
    events
        .iter()
        .filter_map(|e| match e {
            SendEvent::Retrying { reason, .. } => Some(reason.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_cancel_while_awaiting_the_outcome_ends_the_item_unknown() {
    let _watchdog = watchdog("a_cancel_while_awaiting_the_outcome_ends_the_item_unknown");
    let s = SilentSend::start("unknown", &[StopAt::HangAfterDigest]);
    assert!(
        wait_until(Duration::from_secs(60), || s.fake.digests() == 1),
        "no DIGEST: {:?}",
        s.fake.error()
    );
    let (outcome, events, fake, _dir) = s.cancel();
    assert_eq!(
        outcome,
        ItemOutcome::Unknown(
            "canceled after the whole file was sent, before the receiver confirmed it".into()
        )
    );
    assert!(retries(&events).is_empty(), "{events:?}");
    assert!(
        events.contains(&SendEvent::Progress {
            index: 0,
            sent: SilentSend::SIZE,
            resumed: 0
        }),
        "{events:?}"
    );
    assert!(
        wait_until(Duration::from_secs(5), || fake.closed_by_sender() == 1),
        "the sender kept the connection open"
    );
}

#[test]
fn a_cancel_in_the_retry_wait_after_an_unknown_outcome_ends_the_item_unknown() {
    let _watchdog =
        watchdog("a_cancel_in_the_retry_wait_after_an_unknown_outcome_ends_the_item_unknown");
    let s = SilentSend::start("unknown-wait", &[StopAt::CloseAfterDigest]);
    let retried = || {
        let events = s.events.0.lock().unwrap();
        events
            .iter()
            .any(|e| matches!(e, SendEvent::Retrying { .. }))
    };
    assert!(
        wait_until(Duration::from_secs(60), retried),
        "no retry: {:?}",
        s.fake.error()
    );
    let (outcome, events, fake, _dir) = s.cancel();
    assert_eq!(
        outcome,
        ItemOutcome::Unknown(
            "canceled after an earlier attempt sent the whole file, before the receiver \
             confirmed it"
                .into()
        )
    );
    let reasons = retries(&events);
    assert_eq!(reasons.len(), 1, "{events:?}");
    assert!(
        reasons[0].contains("the receiver did not confirm that the file landed"),
        "{reasons:?}"
    );
    assert_eq!(fake.offers(), 1, "the retry wait ended before a new offer");
}

#[test]
fn a_cancel_of_the_retry_after_an_unknown_outcome_ends_the_item_unknown() {
    let _watchdog =
        watchdog("a_cancel_of_the_retry_after_an_unknown_outcome_ends_the_item_unknown");
    let s = SilentSend::start(
        "unknown-retry",
        &[StopAt::CloseAfterDigest, StopAt::HangAtOffer],
    );
    assert!(
        wait_until(Duration::from_secs(60), || s.fake.offers() == 2),
        "no second offer: {:?}",
        s.fake.error()
    );
    let (outcome, events, fake, _dir) = s.cancel();
    assert_eq!(
        outcome,
        ItemOutcome::Unknown(
            "canceled after an earlier attempt sent the whole file, before the receiver \
             confirmed it"
                .into()
        )
    );
    assert_eq!(retries(&events).len(), 1, "{events:?}");
    assert_eq!(fake.digests(), 1);
}
