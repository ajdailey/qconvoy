//! A source that changes during a send is never landed short or removed; an
//! `ACK` whose hash differs from the source's keeps the source; a landed
//! source whose removal failed is removed, not sent again, by the next run;
//! an outbox record left after a landing is answered "landed earlier".

#![allow(clippy::unwrap_used)]

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use common::*;
use qconvoy_core::cancel::CancelToken;
use qconvoy_core::clock::new_id;
use qconvoy_core::sender::{Attempt, ItemOutcome, Link, Outbox, SendEvent, send};
use qconvoy_core::source;
use qconvoy_core::workers::Workers;

// A producer still appending after the file was offered: the attempt stops
// before DIGEST, and the next attempt lands the whole file, never a prefix.
#[test]
fn a_file_that_grows_after_the_offer_lands_whole_and_is_then_removed() {
    let _watchdog = watchdog("a_file_that_grows_after_the_offer_lands_whole_and_is_then_removed");
    let dir = TempDir::new("grow");
    let rx = start_receiver(dir.path(), psk());
    let src = dir.path().join("grow.bin");
    generate(&src, 3 * 32_768 + 5, 3);
    let appended = Arc::new(AtomicBool::new(false));
    let (flag, path) = (Arc::clone(&appended), src.clone());
    let on_event = Arc::new(move |e: SendEvent| {
        if matches!(e, SendEvent::Progress { .. }) && !flag.swap(true, Ordering::SeqCst) {
            let mut f = std::fs::OpenOptions::new()
                .append(true)
                .open(&path)
                .unwrap();
            std::io::Write::write_all(&mut f, b"written after the offer").unwrap();
        }
    });
    let grown = std::fs::read(&src).unwrap().len() + b"written after the offer".len();
    let expected = {
        let mut f = std::fs::read(&src).unwrap();
        f.extend_from_slice(b"written after the offer");
        f
    };
    let mut settings = sender_settings(rx.addr);
    settings.remove_landed = true;
    let workers = Workers::new();
    let outcomes = send(
        settings,
        psk(),
        vec![item(&src, "grow.bin")],
        &workers,
        on_event,
    )
    .unwrap();
    workers.close(Duration::from_secs(5)).unwrap();
    assert!(
        matches!(outcomes[0], ItemOutcome::Landed { .. }),
        "{outcomes:?}"
    );
    assert!(appended.load(Ordering::SeqCst));
    let landed = std::fs::read(rx.landing.join("grow.bin")).unwrap();
    assert_eq!(landed.len(), grown);
    assert!(
        landed == expected,
        "landed content differs from the grown file"
    );
    assert!(!src.exists(), "the landed source is removed");
    rx.stop();
}

// An id that landed with other content (a reused id, or a file changed after
// an unknown outcome) is a conflict: never reported landed, source kept.
#[test]
fn landed_earlier_with_other_content_is_a_conflict() {
    let _watchdog = watchdog("landed_earlier_with_other_content_is_a_conflict");
    let dir = TempDir::new("conflict");
    let rx = start_receiver(dir.path(), psk());
    let (a, b) = (dir.path().join("a.txt"), dir.path().join("b.txt"));
    std::fs::write(&a, b"hello").unwrap();
    std::fs::write(&b, b"world").unwrap();
    let workers = Workers::new();
    let token = CancelToken::new();
    let mut link = Link::connect(&rx.addr.to_string(), &psk(), &token).unwrap();
    let id = new_id().unwrap();
    let progress = |_: u64, _: u64| {};
    let first = link.deliver(id, &item(&a, "a.txt"), &workers, &token, &progress);
    assert_eq!(first, landed("a.txt", false, b"hello"));
    let other = link.deliver(id, &item(&b, "a.txt"), &workers, &token, &progress);
    assert!(
        matches!(&other, Attempt::Conflict(t) if t.contains("other content")),
        "{other:?}"
    );
    link.close();
    workers.close(Duration::from_secs(5)).unwrap();
    assert_eq!(std::fs::read(&b).unwrap(), b"world");
    rx.stop();
}

/// Keeps the removal of `path` failing until dropped; `None` where this
/// account can remove it anyway (root on Unix).
#[cfg(unix)]
fn block_removal(path: &std::path::Path) -> Option<impl Sized> {
    use std::os::unix::fs::PermissionsExt;
    struct Restore(std::path::PathBuf);
    impl Drop for Restore {
        fn drop(&mut self) {
            let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
        }
    }
    let dir = path.parent().unwrap().to_path_buf();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    let restore = Restore(dir.clone());
    std::fs::write(dir.join("probe"), b"")
        .is_err()
        .then_some(restore)
}

/// Keeps the removal of `path` failing until dropped: a handle that does not
/// share delete access.
#[cfg(windows)]
fn block_removal(path: &std::path::Path) -> Option<impl Sized> {
    use std::os::windows::fs::OpenOptionsExt;
    // FILE_SHARE_READ only.
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(path)
        .unwrap();
    Some(held)
}

// The outbox record of a finished send is removed without a directory sync,
// so a crash can leave it. The next run offers its id again, gets "landed
// earlier" with a matching hash, and forgets it. One file lands.
#[test]
fn an_outbox_record_left_after_a_landing_is_answered_landed_earlier() {
    let _watchdog = watchdog("an_outbox_record_left_after_a_landing_is_answered_landed_earlier");
    let dir = TempDir::new("leftover");
    let rx = start_receiver(dir.path(), psk());
    let src = dir.path().join("a.txt");
    std::fs::write(&src, b"payload").unwrap();
    let outbox_dir = dir.path().join("outbox");
    let outbox = Outbox::open(Some(&outbox_dir)).unwrap();
    let stamp = source::stamp(&src, source::identify(&src).unwrap()).unwrap();
    let id = outbox.id_for(&src, &stamp).unwrap().id;
    let workers = Workers::new();
    let token = CancelToken::new();
    let mut link = Link::connect(&rx.addr.to_string(), &psk(), &token).unwrap();
    let first = link.deliver(id, &item(&src, "a.txt"), &workers, &token, &|_, _| {});
    link.close();
    assert_eq!(first, landed("a.txt", false, b"payload"));
    let mut settings = sender_settings(rx.addr);
    settings.outbox_dir = Some(outbox_dir.clone());
    let again = send(
        settings,
        psk(),
        vec![item(&src, "a.txt")],
        &workers,
        Arc::new(|_| {}),
    )
    .unwrap();
    workers.close(Duration::from_secs(5)).unwrap();
    assert_eq!(
        again,
        [ItemOutcome::Landed {
            name: "a.txt".into(),
            earlier: true
        }]
    );
    assert_eq!(std::fs::read_dir(&outbox_dir).unwrap().count(), 0);
    assert_eq!(std::fs::read_dir(&rx.landing).unwrap().count(), 1);
    assert_eq!(rx.received.lock().unwrap().len(), 1);
    rx.stop();
}

// A failed removal keeps the landed mark in the outbox; the next run with the
// receiver gone removes the unchanged source and sends nothing.
#[test]
fn a_landed_source_not_removed_is_removed_by_the_next_run_without_a_send() {
    let _watchdog =
        watchdog("a_landed_source_not_removed_is_removed_by_the_next_run_without_a_send");
    let dir = TempDir::new("unremoved");
    let rx = start_receiver(dir.path(), psk());
    let watched = dir.path().join("watched");
    std::fs::create_dir_all(&watched).unwrap();
    let src = watched.join("a.txt");
    std::fs::write(&src, b"payload").unwrap();
    let mut settings = sender_settings(rx.addr);
    settings.remove_landed = true;
    settings.outbox_dir = Some(dir.path().join("outbox"));
    let Some(blocked) = block_removal(&src) else {
        rx.stop();
        return;
    };
    let workers = Workers::new();
    let first = send(
        settings.clone(),
        psk(),
        vec![item(&src, "a.txt")],
        &workers,
        Arc::new(|_| {}),
    )
    .unwrap();
    drop(blocked);
    assert!(
        matches!(first[0], ItemOutcome::Landed { earlier: false, .. }),
        "{first:?}"
    );
    assert!(src.exists(), "the removal failed");
    rx.stop();
    let second = send(
        settings,
        psk(),
        vec![item(&src, "a.txt")],
        &workers,
        Arc::new(|_| {}),
    )
    .unwrap();
    workers.close(Duration::from_secs(5)).unwrap();
    assert_eq!(
        second,
        [ItemOutcome::Landed {
            name: "a.txt".into(),
            earlier: true
        }]
    );
    assert!(!src.exists(), "the second run removes the source");
    let landed = std::fs::read_dir(&rx.landing).unwrap().count();
    assert_eq!(landed, 1);
    assert_eq!(rx.received.lock().unwrap().len(), 1);
}
