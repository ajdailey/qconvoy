//! Source selection and hashing: `collect` errors for paths it cannot
//! send, a canceled walk and `hash_file`; a source deleted, unreadable or
//! locked after it was chosen.

#![allow(clippy::unwrap_used)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use common::*;
use qconvoy_core::cancel::CancelToken;
use qconvoy_core::escape;
use qconvoy_core::sender::{
    Item, ItemOutcome, OnEvent, SendEvent, SenderSettings, collect, hash_file, send,
};
use qconvoy_core::workers::Workers;

#[test]
fn collect_names_each_path_it_cannot_send_and_keeps_the_rest() {
    let dir = TempDir::new("collect");
    let ok = dir.path().join("ok.txt");
    std::fs::write(&ok, b"x").unwrap();
    let missing = dir.path().join("missing");
    // Extended below on Unix only.
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut paths = vec![ok.clone(), missing.clone()];
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut expected = vec![format!("{}: ", escape::path(&missing))];
    #[cfg(unix)]
    let _socket = {
        let path = dir.path().join("sock");
        let socket = std::os::unix::net::UnixListener::bind(&path).unwrap();
        expected.push(format!("{}: not a file or folder", escape::path(&path)));
        paths.push(path);
        socket
    };
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt;
        let path = dir.path().join(std::ffi::OsStr::from_bytes(b"\xff.txt"));
        std::fs::write(&path, b"x").unwrap();
        expected.push(format!("{}: name is not UTF-8", escape::path(&path)));
        paths.push(path);
    }
    let (items, errors) = collect(&paths, 10, &CancelToken::new());
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].path, ok);
    assert_eq!(errors.len(), expected.len(), "{errors:?}");
    for want in expected {
        assert!(
            errors.iter().any(|e| e.starts_with(&want)),
            "{want} in {errors:?}"
        );
    }
}

#[test]
fn a_canceled_walk_adds_nothing() {
    let dir = TempDir::new("collect-cancel");
    let sub = dir.path().join("d");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(sub.join("a"), b"x").unwrap();
    let token = CancelToken::new();
    token.cancel();
    let (items, errors) = collect(&[sub], 10, &token);
    assert!(items.is_empty() && errors.is_empty(), "{errors:?}");
}

#[cfg(unix)]
#[test]
fn an_unreadable_folder_is_reported_and_the_walk_goes_on() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new("collect-perm");
    let root = dir.path().join("d");
    let locked = root.join("locked");
    std::fs::create_dir_all(&locked).unwrap();
    std::fs::write(root.join("a"), b"x").unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    let readable = std::fs::read_dir(&locked).is_ok();
    let (items, errors) = collect(std::slice::from_ref(&root), 10, &CancelToken::new());
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(items.len(), 1);
    if readable {
        // Root reads any folder.
        assert!(errors.is_empty(), "{errors:?}");
    } else {
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].starts_with(&escape::path(&locked)), "{errors:?}");
    }
}

#[test]
fn hash_file_matches_blake3_and_names_an_open_failure() {
    let dir = TempDir::new("hash");
    let path = dir.path().join("h.bin");
    generate(&path, 3 * MIB + 5, 9);
    let token = CancelToken::new();
    let hash = hash_file(&path, &token).unwrap();
    assert_eq!(hash, *hash_of(&path).as_bytes());
    let missing: PathBuf = dir.path().join("missing");
    let err = hash_file(&missing, &token).unwrap_err();
    assert!(
        err.starts_with(&format!("open {}: ", escape::path(&missing))),
        "{err}"
    );
    token.cancel();
    assert_eq!(hash_file(&path, &token).unwrap_err(), "canceled");
}

fn run(chosen: Item, settings: SenderSettings, on_event: OnEvent) -> ItemOutcome {
    let workers = Workers::new();
    let mut out = send(settings, psk(), vec![chosen], &workers, on_event).unwrap();
    workers.close(Duration::from_secs(10)).unwrap();
    out.remove(0)
}

fn recorder(events: &Events) -> OnEvent {
    let ev = events.clone();
    Arc::new(move |e| ev.0.lock().unwrap().push(e))
}

/// Sends `chosen` with the default 60 s retry window, expects it to fail at
/// once naming the open of its path, and the receiver to count no session
/// afterwards.
fn fails_at_once(rx: &Rx, chosen: Item) {
    let path = chosen.path.clone();
    let events = Events::default();
    let out = run(chosen, sender_settings(rx.addr), recorder(&events));
    let open = format!("open {}: ", escape::path(&path));
    assert!(
        matches!(&out, ItemOutcome::Failed(t) if t.starts_with(&open)),
        "{out:?}"
    );
    let events = events.0.lock().unwrap();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, SendEvent::Connected { .. }))
            && !events
                .iter()
                .any(|e| matches!(e, SendEvent::Retrying { .. })),
        "{events:?}"
    );
    assert!(wait_until(Duration::from_secs(10), || {
        rx.transfers.count() == 0
    }));
}

#[test]
fn a_deleted_source_fails_at_once_and_the_session_ends() {
    let _watchdog = watchdog("a_deleted_source_fails_at_once_and_the_session_ends");
    let dir = TempDir::new("deleted");
    let rx = start_receiver(dir.path(), psk());
    let a = dir.path().join("a.txt");
    std::fs::write(&a, b"a").unwrap();
    let chosen = item(&a, "a.txt");
    std::fs::remove_file(&a).unwrap();
    fails_at_once(&rx, chosen);
    rx.stop();
}

/// Denies reading `path` to every account; false when the account still
/// opens it (root on Unix).
#[cfg(unix)]
fn deny_read(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o000)).unwrap();
    std::fs::File::open(path).is_err()
}

// A deny entry for Everyone (S-1-1-0) on read-data; removal stays allowed.
#[cfg(windows)]
fn deny_read(path: &Path) -> bool {
    let denied = std::process::Command::new("icacls")
        .arg(path)
        .args(["/deny", "*S-1-1-0:(RD)"])
        .status()
        .is_ok_and(|s| s.success());
    denied && std::fs::File::open(path).is_err()
}

#[test]
fn an_unreadable_source_fails_at_once_and_the_session_ends() {
    let _watchdog = watchdog("an_unreadable_source_fails_at_once_and_the_session_ends");
    let dir = TempDir::new("unreadable");
    let rx = start_receiver(dir.path(), psk());
    let a = dir.path().join("a.txt");
    std::fs::write(&a, b"a").unwrap();
    let chosen = item(&a, "a.txt");
    if deny_read(&a) {
        fails_at_once(&rx, chosen);
    }
    rx.stop();
}

#[cfg(windows)]
#[test]
fn a_locked_source_retries_on_the_open_session_and_lands_after_the_unlock() {
    use std::os::windows::fs::OpenOptionsExt;
    use std::sync::Mutex;
    let _watchdog =
        watchdog("a_locked_source_retries_on_the_open_session_and_lands_after_the_unlock");
    let dir = TempDir::new("locked");
    let rx = start_receiver(dir.path(), psk());
    let a = dir.path().join("a.txt");
    std::fs::write(&a, b"a").unwrap();
    let chosen = item(&a, "a.txt");
    // No sharing: the sender's open fails with ERROR_SHARING_VIOLATION.
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&a)
        .unwrap();
    let held = Arc::new(Mutex::new(Some(held)));
    let events = Events::default();
    let ev = events.clone();
    let out = run(
        chosen,
        sender_settings(rx.addr),
        Arc::new(move |e| {
            if matches!(e, SendEvent::Retrying { .. }) {
                drop(held.lock().unwrap().take());
            }
            ev.0.lock().unwrap().push(e);
        }),
    );
    assert_eq!(landed_name(&out), "a.txt");
    let retried: Vec<(String, bool)> = events
        .0
        .lock()
        .unwrap()
        .iter()
        .filter_map(|e| match e {
            SendEvent::Retrying {
                reason, connected, ..
            } => Some((reason.clone(), *connected)),
            _ => None,
        })
        .collect();
    assert_eq!(retried.len(), 1, "{retried:?}");
    assert!(
        retried[0]
            .0
            .starts_with(&format!("open {}: ", escape::path(&a)))
            && retried[0].1,
        "{retried:?}"
    );
    assert!(wait_until(Duration::from_secs(10), || {
        rx.transfers.count() == 0
    }));
    rx.stop();
}
