//! Landing recovery at receiver start for each state a crash leaves behind,
//! and a placed landing whose landed record failed while the receiver runs.

#![allow(clippy::unwrap_used)]

mod common;

use std::time::Duration;

use common::*;
use qconvoy_core::cancel::CancelToken;
use qconvoy_core::clock::{new_id, now_ms};
use qconvoy_core::receiver::ReceiverSettings;
use qconvoy_core::records::{LandedEntry, Records, ResumeEntry, landed_in};
use qconvoy_core::sender::{Attempt, Link};
use qconvoy_core::workers::Workers;
use qconvoy_proto::id::MessageId;
use qconvoy_proto::reason::Reason;
use qconvoy_proto::sender::Outcome;

fn settings(dir: &TempDir) -> ReceiverSettings {
    let mut s = ReceiverSettings::new("127.0.0.1:0".parse().unwrap(), dir.path().join("in"));
    s.staging_dir = dir.path().join("in.staging");
    std::fs::create_dir_all(&s.landing_dir).unwrap();
    s
}

fn landed_names(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

// Each state of the recovery matrix: what a crash left, what a consumer of
// the landing directory or another process did before the restart, and the
// outcome. A missing staging file means placement happened, so the id is
// recorded landed even when the consumer took the landed file.
#[test]
fn recovery_records_placed_landings_and_lands_unplaced_ones_once() {
    let _watchdog = watchdog("recovery_records_placed_landings_and_lands_unplaced_ones_once");
    let dir = TempDir::new("recover-states");
    let s = settings(&dir);
    let records = Records::open(&s.staging_dir, 1000).unwrap();
    let landing = s.landing_dir.clone();
    // Renamed into place, then taken by the consumer: neither file is left.
    let taken = new_id().unwrap();
    plant_intent(&records, taken, "a.txt", b"taken");
    std::fs::remove_file(records.staging_file(taken)).unwrap();
    // Renamed into place and still there.
    let placed = new_id().unwrap();
    plant_intent(&records, placed, "b.txt", b"placed");
    std::fs::rename(records.staging_file(placed), landing.join("b.txt")).unwrap();
    // Hard-linked, staging name not yet removed.
    let linked = new_id().unwrap();
    plant_intent(&records, linked, "c.txt", b"linked");
    std::fs::hard_link(records.staging_file(linked), landing.join("c.txt")).unwrap();
    // Landed record written, landing record not yet removed.
    let done = new_id().unwrap();
    let intent = plant_intent(&records, done, "d.txt", b"done");
    std::fs::rename(records.staging_file(done), landing.join("d.txt")).unwrap();
    records
        .put_landed(
            &LandedEntry {
                id: done,
                size: 4,
                landed_name: "d.txt".into(),
                landed_ms: 1,
            },
            &intent.hash,
        )
        .unwrap();
    // Not placed; another process put a file of the same size under the
    // chosen name. It stays, and the staged file lands beside it.
    let foreign = new_id().unwrap();
    plant_intent(&records, foreign, "e.txt", b"staged");
    std::fs::write(landing.join("e.txt"), b"theirs").unwrap();
    // Not placed under its second candidate: the next one counts from the
    // offered name, not from the candidate.
    let suffix = new_id().unwrap();
    let mut intent = plant_intent(&records, suffix, "f (1).txt", b"suffix");
    intent.base_name = "f.txt".into();
    records.put_intent(&intent).unwrap();
    std::fs::write(landing.join("f.txt"), b"other").unwrap();
    std::fs::write(landing.join("f (1).txt"), b"other").unwrap();
    // A staging file rewritten after verification is not landed.
    let rewritten = new_id().unwrap();
    plant_intent(&records, rewritten, "g.txt", b"staged");
    std::fs::write(records.staging_file(rewritten), b"rewritten").unwrap();
    // A landing record that does not parse.
    let corrupt_id = new_id().unwrap();
    let corrupt = s
        .staging_dir
        .join("records")
        .join("landing")
        .join(corrupt_id.to_string());
    std::fs::write(&corrupt, b"not a record").unwrap();

    let rx = start_with(s, psk());
    for (id, name) in [
        (taken, "a.txt"),
        (placed, "b.txt"),
        (linked, "c.txt"),
        (done, "d.txt"),
        (foreign, "e (1).txt"),
        (suffix, "f (2).txt"),
    ] {
        let (entry, _) = landed_in(records.staging_dir(), id).unwrap().unwrap();
        assert_eq!(entry.landed_name, name);
        assert!(!records.staging_file(id).exists(), "{name}");
    }
    let (_, hash) = landed_in(records.staging_dir(), taken).unwrap().unwrap();
    assert_eq!(hash, *blake3::hash(b"taken").as_bytes());
    assert!(
        landed_in(records.staging_dir(), rewritten)
            .unwrap()
            .is_none()
    );
    assert!(!records.staging_file(rewritten).exists());
    assert_eq!(
        landed_names(&rx.landing),
        [
            "b.txt",
            "c.txt",
            "d.txt",
            "e (1).txt",
            "e.txt",
            "f (1).txt",
            "f (2).txt",
            "f.txt"
        ]
    );
    assert_eq!(std::fs::read(rx.landing.join("e.txt")).unwrap(), b"theirs");
    assert_eq!(
        std::fs::read(rx.landing.join("e (1).txt")).unwrap(),
        b"staged"
    );
    assert_eq!(
        std::fs::read(rx.landing.join("f (2).txt")).unwrap(),
        b"suffix"
    );
    let left = records.intents();
    assert_eq!(left.len(), 1, "only the corrupt record stays");
    assert!(left[0].is_err());
    assert!(records.has_intent(corrupt_id));
    let received = rx.received.lock().unwrap().clone();
    assert_eq!(received.len(), 5, "{received:?}");
    rx.stop();
}

/// Puts a directory at the landed log of `id`'s hour, so the landed record
/// cannot be appended while lookups still work, or removes it.
fn break_landed(staging: &std::path::Path, id: MessageId, broken: bool) {
    let hour = id.unix_ms() / 3_600_000;
    let path = staging
        .join("records")
        .join("landed")
        .join(format!("{hour}.0.log"));
    if broken {
        std::fs::create_dir(&path).unwrap();
    } else {
        std::fs::remove_dir(&path).unwrap();
    }
}

// A landing placed but not recorded answers LANDING_FAILED, then
// IN_PROGRESS to a re-offer, and never restarts the transfer: the landing
// thread records it once the landed records can be written, and the next
// re-offer is answered "landed earlier". One file lands.
#[test]
fn a_placed_landing_whose_record_failed_is_recorded_later_and_lands_once() {
    let _watchdog =
        watchdog("a_placed_landing_whose_record_failed_is_recorded_later_and_lands_once");
    // On a failure the debug log names the side that ended the session.
    log_to_stderr();
    let dir = TempDir::new("recover-live");
    let s = settings(&dir);
    let staging = s.staging_dir.clone();
    let rx = start_with(s, psk());
    let src = dir.path().join("a.txt");
    std::fs::write(&src, b"payload").unwrap();
    let workers = Workers::new();
    let token = CancelToken::new();
    let mut link = Link::connect(&rx.addr.to_string(), &psk(), &token).unwrap();
    let id = new_id().unwrap();
    let progress = |_: u64, _: u64| {};
    break_landed(&staging, id, true);
    let failed = link.deliver(id, &item(&src, "a.txt"), &workers, &token, &progress);
    assert_eq!(
        failed,
        Attempt::Done(Outcome::Retry(Some(Reason::LandingFailed.into())))
    );
    let again = link.deliver(id, &item(&src, "a.txt"), &workers, &token, &progress);
    assert_eq!(
        again,
        Attempt::Done(Outcome::Retry(Some(Reason::InProgress.into())))
    );
    break_landed(&staging, id, false);
    let records = Records::open(&staging, 1000).unwrap();
    assert!(
        wait_until(Duration::from_secs(10), || {
            // The landing record goes last; until then a re-offer is IN_PROGRESS.
            !records.has_intent(id)
                && landed_in(records.staging_dir(), id).is_ok_and(|e| e.is_some())
        }),
        "the landing thread records the placed file"
    );
    let earlier = link.deliver(id, &item(&src, "a.txt"), &workers, &token, &progress);
    assert_eq!(
        earlier,
        landed("a.txt", true, b"payload"),
        "session end: {:?}",
        link.end()
    );
    link.close();
    workers.close(Duration::from_secs(5)).unwrap();
    assert_eq!(landed_names(&rx.landing), ["a.txt"]);
    rx.stop();
}

// The resume and landing records of a landed id are removed without a
// directory sync, so a crash can leave either. Recovery removes both; a
// resume record left alone does not restart the transfer, and a re-offer is
// answered "landed earlier". One file lands.
#[test]
fn records_left_after_a_landing_are_removed_or_answered_landed_earlier() {
    let _watchdog = watchdog("records_left_after_a_landing_are_removed_or_answered_landed_earlier");
    let dir = TempDir::new("recover-leftover");
    let src = dir.path().join("a.txt");
    std::fs::write(&src, b"payload").unwrap();
    let id = new_id().unwrap();
    let workers = Workers::new();
    let token = CancelToken::new();
    let progress = |_: u64, _: u64| {};
    let deliver = |rx: &Rx| {
        let mut link = Link::connect(&rx.addr.to_string(), &psk(), &token).unwrap();
        let attempt = link.deliver(id, &item(&src, "a.txt"), &workers, &token, &progress);
        link.close();
        attempt
    };
    let rx = start_with(settings(&dir), psk());
    assert_eq!(deliver(&rx), landed("a.txt", false, b"payload"));
    rx.stop();

    let records = Records::open(&dir.path().join("in.staging"), 1000).unwrap();
    let leave_resume = || {
        records
            .put_resume(&ResumeEntry {
                id,
                size: 7,
                offered_name: b"a.txt".to_vec(),
                confirmed: 1,
                touched_ms: now_ms(),
            })
            .unwrap();
    };
    leave_resume();
    plant_intent(&records, id, "a.txt", b"payload");
    std::fs::remove_file(records.staging_file(id)).unwrap();
    let rx = start_with(settings(&dir), psk());
    assert!(
        !records.has_intent(id),
        "recovery removes the landing record"
    );
    assert!(
        records.resume(id).is_none(),
        "recovery removes the resume record"
    );

    leave_resume();
    assert_eq!(deliver(&rx), landed("a.txt", true, b"payload"));
    workers.close(Duration::from_secs(5)).unwrap();
    assert_eq!(landed_names(&rx.landing), ["a.txt"]);
    assert!(
        rx.received.lock().unwrap().is_empty(),
        "nothing lands again"
    );
    rx.stop();
}
