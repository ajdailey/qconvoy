//! End-to-end transfers between a receiver and a sender on loopback.

// Helper functions and closures outside #[test] bodies.
#![allow(clippy::unwrap_used)]

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use qconvoy_core::cancel::CancelToken;
use qconvoy_core::clock::new_id;
use qconvoy_core::receiver::ReceiverSettings;
use qconvoy_core::sender::{Attempt, Item, ItemOutcome, Link, SendEvent, send};
use qconvoy_core::workers::Workers;
use qconvoy_proto::key::Psk;
use qconvoy_proto::limits::{CHUNK_SIZE, SYNC_INTERVAL_CHUNKS};
use qconvoy_proto::reason::Reason;
use qconvoy_proto::sender::{Failure, Outcome, SessionEnd};

fn run_send(
    settings: qconvoy_core::sender::SenderSettings,
    key: Psk,
    items: Vec<Item>,
    events: &Events,
) -> Vec<ItemOutcome> {
    let workers = Workers::new();
    let ev = events.clone();
    let out = send(
        settings,
        key,
        items,
        &workers,
        Arc::new(move |e| ev.0.lock().unwrap().push(e)),
    )
    .unwrap();
    workers.close(Duration::from_secs(10)).unwrap();
    out
}

#[test]
fn files_land_intact_under_unique_names() {
    let _watchdog = watchdog("files_land_intact_under_unique_names");
    let dir = TempDir::new("e2e");
    let rx = start_receiver(dir.path(), psk());
    let src = dir.path().join("src");
    std::fs::create_dir_all(src.join("b")).unwrap();
    // The last size crosses the sync interval and the chunk and read buffers.
    let sizes = [0, 1, CHUNK_SIZE, CHUNK_SIZE + 1, SYNC_BYTES + 4 * MIB + 7];
    let mut items = Vec::new();
    for (i, size) in sizes.iter().enumerate() {
        let p = src.join(format!("f{i}.bin"));
        generate(&p, *size, i as u64 + 1);
        items.push(item(&p, &format!("f{i}.bin")));
    }
    generate(&src.join("b/f1.bin"), 10, 99);
    items.push(item(&src.join("b/f1.bin"), "f1.bin"));
    let mut settings = sender_settings(rx.addr);
    settings.sessions = 2;
    let outcomes = run_send(settings, psk(), items.clone(), &Events::default());
    let names: Vec<&str> = outcomes.iter().map(landed_name).collect();
    assert!(names.contains(&"f1 (1).bin"), "{names:?}");
    for (item, name) in items.iter().zip(&names) {
        assert_eq!(
            hash_of(&item.path),
            hash_of(&rx.landing.join(name)),
            "{name}"
        );
    }
    let received = rx.received.lock().unwrap().clone();
    assert_eq!(received.len(), items.len());
    // The sender's source address: the loopback interface the test bound.
    assert!(
        received
            .iter()
            .all(|r| r.peer.is_some_and(|p| p.ip().is_loopback())),
        "{received:?}"
    );
    rx.stop();
    let leftovers: Vec<_> = std::fs::read_dir(&rx.staging)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().unwrap().is_file())
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[test]
fn a_repeated_id_is_answered_from_the_landed_record() {
    let _watchdog = watchdog("a_repeated_id_is_answered_from_the_landed_record");
    let dir = TempDir::new("dup");
    let rx = start_receiver(dir.path(), psk());
    let a = dir.path().join("a.txt");
    let b = dir.path().join("b.txt");
    std::fs::write(&a, b"hello").unwrap();
    std::fs::write(&b, b"hello, longer").unwrap();
    let workers = Workers::new();
    let token = CancelToken::new();
    let mut link = Link::connect(&rx.addr.to_string(), &psk(), &token).unwrap();
    let id = new_id().unwrap();
    let progress = |_: u64, _: u64| {};
    let first = link.deliver(id, &item(&a, "a.txt"), &workers, &token, &progress);
    assert_eq!(
        first,
        Attempt::Done(Outcome::Landed {
            name: b"a.txt".to_vec(),
            earlier: false
        })
    );
    let again = link.deliver(id, &item(&a, "a.txt"), &workers, &token, &progress);
    assert_eq!(
        again,
        Attempt::Done(Outcome::Landed {
            name: b"a.txt".to_vec(),
            earlier: true
        })
    );
    let conflict = link.deliver(id, &item(&b, "a.txt"), &workers, &token, &progress);
    assert_eq!(
        conflict,
        Attempt::Done(Outcome::Failed(Failure::Refused(Reason::IdConflict.into())))
    );
    link.close();
    workers.close(Duration::from_secs(5)).unwrap();
    assert_eq!(std::fs::read_dir(&rx.landing).unwrap().count(), 1);
    rx.stop();
}

#[test]
fn past_the_landed_record_cap_a_new_id_is_refused_landed_records_full() {
    let _watchdog = watchdog("past_the_landed_record_cap_a_new_id_is_refused_landed_records_full");
    let dir = TempDir::new("cap");
    let mut settings = ReceiverSettings::new("127.0.0.1:0".parse().unwrap(), dir.path().join("in"));
    settings.staging_dir = dir.path().join("in.staging");
    settings.max_landed_records = 1;
    let rx = start_with(settings, psk());
    let a = dir.path().join("a.txt");
    std::fs::write(&a, b"hello").unwrap();
    let workers = Workers::new();
    let token = CancelToken::new();
    let mut link = Link::connect(&rx.addr.to_string(), &psk(), &token).unwrap();
    let id = new_id().unwrap();
    let progress = |_: u64, _: u64| {};
    let landed = |earlier| {
        Attempt::Done(Outcome::Landed {
            name: b"a.txt".to_vec(),
            earlier,
        })
    };
    let first = link.deliver(id, &item(&a, "a.txt"), &workers, &token, &progress);
    assert_eq!(first, landed(false));
    let refused = Attempt::Done(Outcome::Retry(Some(Reason::LandedRecordsFull.into())));
    for _ in 0..2 {
        let other = new_id().unwrap();
        let got = link.deliver(other, &item(&a, "a.txt"), &workers, &token, &progress);
        assert_eq!(got, refused);
    }
    let again = link.deliver(id, &item(&a, "a.txt"), &workers, &token, &progress);
    assert_eq!(again, landed(true));
    link.close();
    workers.close(Duration::from_secs(5)).unwrap();
    assert_eq!(std::fs::read_dir(&rx.landing).unwrap().count(), 1);
    rx.stop();
}

#[test]
fn a_wrong_key_fails_without_retrying() {
    let _watchdog = watchdog("a_wrong_key_fails_without_retrying");
    let dir = TempDir::new("key");
    let rx = start_receiver(dir.path(), psk());
    let a = dir.path().join("a.txt");
    std::fs::write(&a, b"x").unwrap();
    let outcomes = run_send(
        sender_settings(rx.addr),
        Psk::from_bytes([1; 32]),
        vec![item(&a, "a.txt")],
        &Events::default(),
    );
    match &outcomes[0] {
        ItemOutcome::Failed(text) => assert!(text.contains("AUTH_FAILED"), "{text}"),
        other => panic!("{other:?}"),
    }
    rx.stop();
}

#[test]
fn a_file_replaced_after_it_was_chosen_fails_and_sends_nothing() {
    let _watchdog = watchdog("a_file_replaced_after_it_was_chosen_fails_and_sends_nothing");
    let dir = TempDir::new("swap");
    let rx = start_receiver(dir.path(), psk());
    let a = dir.path().join("a.txt");
    std::fs::write(&a, b"chosen").unwrap();
    let chosen = item(&a, "a.txt");
    std::fs::rename(&a, dir.path().join("kept")).unwrap();
    std::fs::write(&a, b"swapped in").unwrap();
    let outcomes = run_send(
        sender_settings(rx.addr),
        psk(),
        vec![chosen],
        &Events::default(),
    );
    match &outcomes[0] {
        ItemOutcome::Failed(text) => assert!(text.contains("replaced"), "{text}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(std::fs::read_dir(&rx.landing).unwrap().count(), 0);
    rx.stop();
}

#[test]
fn a_cut_connection_resumes_from_the_confirmed_chunk() {
    let _watchdog = watchdog("a_cut_connection_resumes_from_the_confirmed_chunk");
    log_to_stderr();
    let dir = TempDir::new("resume");
    let rx = start_receiver(dir.path(), psk());
    let src = dir.path().join("big.bin");
    generate(&src, 2 * SYNC_BYTES + 3, 7);
    let proxy = Proxy::new(rx.addr, SYNC_BYTES + 32 * MIB);
    let events = Events::default();
    let outcomes = run_send(
        sender_settings(proxy.addr),
        psk(),
        vec![item(&src, "big.bin")],
        &events,
    );
    assert_eq!(landed_name(&outcomes[0]), "big.bin");
    let resumed = events.resumed();
    eprintln!(
        "resumed at {:?}; outcome {:?}",
        resumed.first(),
        outcomes[0]
    );
    assert_same_file(&src, &rx.landing.join("big.bin"));
    assert!(!resumed.is_empty(), "no resume");
    assert_eq!(resumed[0] % SYNC_BYTES, 0);
    rx.stop();
}

#[test]
fn a_cut_after_the_retry_window_still_resumes() {
    let _watchdog = watchdog("a_cut_after_the_retry_window_still_resumes");
    let dir = TempDir::new("window");
    let rx = start_receiver(dir.path(), psk());
    let src = dir.path().join("big.bin");
    generate(&src, 2 * SYNC_BYTES + 3, 8);
    // The first attempt outlasts the window: it stalls 3 s at the cut.
    let proxy = Proxy::stalling(rx.addr, SYNC_BYTES + 32 * MIB, Duration::from_secs(3));
    let mut settings = sender_settings(proxy.addr);
    settings.retry_for = Duration::from_secs(2);
    let events = Events::default();
    let outcomes = run_send(settings, psk(), vec![item(&src, "big.bin")], &events);
    assert!(
        matches!(outcomes[0], ItemOutcome::Landed { .. }),
        "{outcomes:?}; proxy error: {:?}",
        proxy.error()
    );
    assert_eq!(hash_of(&src), hash_of(&rx.landing.join("big.bin")));
    let resumed = events.resumed();
    assert!(resumed.first().is_some_and(|r| *r > 0), "{resumed:?}");
    rx.stop();
}

#[test]
fn content_changed_before_a_resume_is_hash_mismatch_then_restarts() {
    let _watchdog = watchdog("content_changed_before_a_resume_is_hash_mismatch_then_restarts");
    let dir = TempDir::new("mismatch");
    let rx = start_receiver(dir.path(), psk());
    let src = dir.path().join("big.bin");
    generate(&src, SYNC_BYTES + 32 * MIB, 8);
    let proxy = Proxy::new(rx.addr, SYNC_BYTES + 16 * MIB);
    let events = Events::default();
    let ev = events.clone();
    let path = src.clone();
    let workers = Workers::new();
    let outcomes = send(
        sender_settings(proxy.addr),
        psk(),
        vec![item(&src, "big.bin")],
        &workers,
        Arc::new(move |e| {
            if matches!(e, SendEvent::Retrying { .. })
                && !ev
                    .0
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|e| matches!(e, SendEvent::Retrying { .. }))
            {
                // Same size, different first byte: the staged prefix no longer matches.
                let mut bytes = std::fs::read(&path).unwrap();
                bytes[0] ^= 0xff;
                std::fs::write(&path, bytes).unwrap();
            }
            ev.0.lock().unwrap().push(e);
        }),
    )
    .unwrap();
    workers.close(Duration::from_secs(10)).unwrap();
    assert_eq!(landed_name(&outcomes[0]), "big.bin");
    assert_eq!(hash_of(&src), hash_of(&rx.landing.join("big.bin")));
    let reasons: Vec<String> = events
        .0
        .lock()
        .unwrap()
        .iter()
        .filter_map(|e| match e {
            SendEvent::Retrying { reason, .. } => Some(reason.clone()),
            _ => None,
        })
        .collect();
    assert!(
        reasons.iter().any(|r| r.contains("HASH_MISMATCH")),
        "{reasons:?}"
    );
    // Each wait ends with RetryStarted before the next attempt reports.
    let events = events.0.lock().unwrap();
    for (i, e) in events.iter().enumerate() {
        if matches!(e, SendEvent::Retrying { .. }) {
            assert!(
                matches!(
                    events.get(i + 1),
                    Some(SendEvent::RetryStarted { index: 0 })
                ),
                "{events:?}"
            );
        }
    }
    drop(events);
    rx.stop();
}

#[test]
fn a_second_session_on_the_same_id_displaces_the_first() {
    let _watchdog = watchdog("a_second_session_on_the_same_id_displaces_the_first");
    let dir = TempDir::new("displace");
    let rx = start_receiver(dir.path(), psk());
    let src = dir.path().join("d.bin");
    let size = SYNC_BYTES + 8 * MIB;
    generate(&src, size, 9);
    let id = new_id().unwrap();
    let mut first = Raw::connect(rx.addr, psk());
    assert_eq!(first.offer(id, size, "d.bin"), 0);
    first.send_chunks(&src, 0, SYNC_INTERVAL_CHUNKS + 10);
    // The confirmed count reaches the interval once that sync is recorded.
    let resume = rx.staging.join("records/resume").join(id.to_string());
    let synced = format!("confirmed={SYNC_INTERVAL_CHUNKS}");
    assert!(wait_until(Duration::from_secs(10), || {
        std::fs::read_to_string(&resume).is_ok_and(|t| t.contains(&synced))
    }));
    let workers = Workers::new();
    let token = CancelToken::new();
    let mut link = Link::connect(&rx.addr.to_string(), &psk(), &token).unwrap();
    let progress = |_: u64, _: u64| {};
    let got = link.deliver(id, &item(&src, "d.bin"), &workers, &token, &progress);
    assert!(
        matches!(got, Attempt::Done(Outcome::Landed { .. })),
        "{got:?}"
    );
    assert_eq!(
        first.wait_end(Duration::from_secs(5)),
        Some(SessionEnd::Refused(Reason::Displaced.into()))
    );
    link.close();
    workers.close(Duration::from_secs(5)).unwrap();
    assert_eq!(hash_of(&src), hash_of(&rx.landing.join("d.bin")));
    rx.stop();
}

#[cfg(unix)]
#[test]
fn a_staging_failure_keeps_the_intact_prefix_for_the_resume() {
    let _watchdog = watchdog("a_staging_failure_keeps_the_intact_prefix_for_the_resume");
    let _watchdog = watchdog("a_staging_failure_keeps_the_intact_prefix_for_the_resume");
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new("stagefail");
    let rx = start_receiver(dir.path(), psk());
    let src = dir.path().join("s.bin");
    let size = 2 * SYNC_BYTES + 8 * MIB;
    generate(&src, size, 10);
    let id = new_id().unwrap();
    let mut raw = Raw::connect(rx.addr, psk());
    raw.offer(id, size, "s.bin");
    raw.send_chunks(&src, 0, SYNC_INTERVAL_CHUNKS);
    let resume_dir = rx.staging.join("records/resume");
    let record = resume_dir.join(id.to_string());
    let synced = format!("confirmed={SYNC_INTERVAL_CHUNKS}");
    assert!(wait_until(Duration::from_secs(10), || {
        std::fs::read_to_string(&record).is_ok_and(|t| t.contains(&synced))
    }));
    // A read-only record directory fails the next record write.
    std::fs::set_permissions(&resume_dir, std::fs::Permissions::from_mode(0o500)).unwrap();
    let writable = std::fs::write(resume_dir.join("probe"), b"").is_ok();
    if !writable {
        raw.send_chunks(&src, SYNC_INTERVAL_CHUNKS, 2 * SYNC_INTERVAL_CHUNKS);
        let end = raw.wait_end(Duration::from_secs(10));
        assert_eq!(end, Some(SessionEnd::Refused(Reason::StagingFailed.into())));
    }
    std::fs::set_permissions(&resume_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    if writable {
        // Running as root: permissions do not fail the write.
        let _ = std::fs::remove_file(resume_dir.join("probe"));
        drop(raw);
        rx.stop();
        return;
    }
    let workers = Workers::new();
    let token = CancelToken::new();
    let mut link = Link::connect(&rx.addr.to_string(), &psk(), &token).unwrap();
    let resumed_from = std::cell::Cell::new(0);
    let progress = |_: u64, first: u64| resumed_from.set(first);
    let got = link.deliver(id, &item(&src, "s.bin"), &workers, &token, &progress);
    assert_eq!(resumed_from.get(), SYNC_INTERVAL_CHUNKS);
    assert!(
        matches!(got, Attempt::Done(Outcome::Landed { .. })),
        "{got:?}"
    );
    link.close();
    workers.close(Duration::from_secs(5)).unwrap();
    assert_eq!(hash_of(&src), hash_of(&rx.landing.join("s.bin")));
    rx.stop();
}
