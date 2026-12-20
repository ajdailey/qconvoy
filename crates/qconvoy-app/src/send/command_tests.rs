//! Controller tests of the Send commands and dialog answers: add, key
//! entry and display, moves, row requests, Test Connection failure and
//! Text tab file cleanup.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use qconvoy_core::escape;
use qconvoy_core::sender::Item;
use qconvoy_proto::key::Psk;

use super::tests::{Rig, bare, bare_with, rig};
use super::{Add, SendMsg, Source};
use crate::keymap::CommandId;
use crate::testkit::{FakeEngine, key_file};
use crate::view::{Answer, Ask, FileKind, Request, Secret};

const INVALID: &str = "The text is not a QConvoy key; paste the key text from the receiver";

fn last(r: &Rig) -> Ask {
    r.c.view().rec.asks.last().expect("a dialog").1.clone()
}

fn answer(r: &mut Rig, a: Answer) {
    let id = r.c.view().rec.last_ask();
    r.c.answer(id, a);
}

fn secret(text: &str) -> Answer {
    Answer::Secret(Secret(text.to_string().into()))
}

fn shown_key(r: &Rig) -> Option<String> {
    r.c.view().rec.requests.iter().rev().find_map(|q| match q {
        Request::ShowKeyText(s) => Some(s.to_string()),
        _ => None,
    })
}

fn key_text() -> String {
    Psk::from_bytes([7; 32]).to_key_text().to_string()
}

#[test]
fn add_folder_and_add_files_report_the_count_and_the_first_error() {
    let mut r = rig(false);
    let folder = r.dir.path().join("out");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("x"), b"x").unwrap();
    std::fs::write(folder.join("y"), b"y").unwrap();
    r.c.command(CommandId::AddFolder);
    assert!(matches!(last(&r), Ask::Open(FileKind::SendFolder)));
    answer(&mut r, Answer::Path(folder.clone()));
    r.settle();
    assert_eq!(r.c.view().names(), ["x", "y"]);
    assert_eq!(r.c.view().rec.status, "Added 2 files");

    r.c.command(CommandId::AddFiles);
    assert!(matches!(last(&r), Ask::OpenFiles(FileKind::Send)));
    let missing = r.dir.path().join("missing");
    answer(
        &mut r,
        Answer::Paths(vec![folder.join("x"), missing.clone()]),
    );
    r.settle();
    let status = r.c.view().rec.status.clone();
    assert!(
        status.starts_with("Added 1 file; 1 not added: "),
        "{status}"
    );
    assert!(status.contains(&escape::path(&missing)), "{status}");
    assert_eq!(r.c.view().names().len(), 3);
}

#[test]
fn show_key_reads_the_key_file_each_time() {
    let mut r = rig(false);
    r.c.command(CommandId::ShowKey);
    r.settle();
    assert_eq!(shown_key(&r).as_deref(), Some(key_text().as_str()));
    let path = r.c.base.fields.key_file.clone().unwrap();
    std::fs::remove_file(&path).unwrap();
    let requests = r.c.view().rec.requests.len();
    r.c.command(CommandId::ShowKey);
    r.settle();
    assert_eq!(r.c.view().rec.requests.len(), requests, "nothing shown");
    let status = r.c.view().rec.status.clone();
    assert!(status.contains(&escape::path(&path)), "{status}");
}

#[test]
fn enter_key_refuses_bad_text_and_writes_a_key_file() {
    let mut r = bare(false);
    r.c.command(CommandId::EnterKey);
    assert!(matches!(last(&r), Ask::KeyText));
    answer(&mut r, secret("not a key"));
    assert_eq!(r.c.view().rec.status, INVALID);
    assert!(r.c.base.key.is_none());

    // The parent is a file, so the write fails on every platform.
    let blocked = r.dir.path().join("plain");
    std::fs::write(&blocked, b"").unwrap();
    let bad = blocked.join("k.key");
    r.c.command(CommandId::EnterKey);
    answer(&mut r, secret(&key_text()));
    assert!(matches!(last(&r), Ask::Save(FileKind::Key)));
    answer(&mut r, Answer::Path(bad.clone()));
    r.settle();
    let status = r.c.view().rec.status.clone();
    assert!(status.starts_with(&escape::path(&bad)), "{status}");
    assert!(r.c.base.key.is_none());

    let path = r.dir.path().join("entered.key");
    r.c.command(CommandId::EnterKey);
    answer(&mut r, secret(&key_text()));
    answer(&mut r, Answer::Path(path.clone()));
    r.settle();
    assert_eq!(r.c.view().fields.key_file.as_ref(), Some(&path));
    let expected = Psk::from_bytes([7; 32]).fingerprint().to_string();
    assert_eq!(r.c.view().rec.fingerprint.as_ref(), Some(&expected));
    let (psk, _) = qconvoy_core::keyfile::read_key_file(&path).unwrap();
    assert_eq!(psk.fingerprint().to_string(), expected);
}

#[test]
fn a_key_entered_for_a_keyless_profile_is_shown_from_memory() {
    let mut r = bare(false);
    r.c.set_host("receiver.example.test");
    r.c.command(CommandId::SaveProfileAs);
    answer(&mut r, Answer::Text("Keyless".into()));
    r.c.switch_profile(0);
    assert!(matches!(last(&r), Ask::KeyText));
    answer(&mut r, secret("not a key"));
    assert_eq!(r.c.view().rec.status, INVALID);
    assert!(r.c.base.key.is_none());
    r.c.switch_profile(0);
    answer(&mut r, secret(&key_text()));
    r.c.command(CommandId::ShowKey);
    assert!(!r.c.base.busy(), "no key file to read");
    assert_eq!(shown_key(&r).as_deref(), Some(key_text().as_str()));
    r.settle();
}

#[test]
fn browse_key_opens_the_chooser_only_while_idle() {
    let mut r = bare(false);
    let (path, _) = key_file(r.dir.path());
    r.c.browse_key();
    assert!(matches!(last(&r), Ask::Open(FileKind::Key)));
    answer(&mut r, Answer::Path(path.clone()));
    r.settle();
    assert_eq!(r.c.base.fields.key_file.as_ref(), Some(&path));
    assert!(r.c.view().rec.fingerprint.is_some());

    let mut r = rig(true);
    r.add(&["a"]);
    r.c.command(CommandId::Send);
    let asks = r.c.view().rec.asks.len();
    r.c.browse_key();
    assert_eq!(r.c.view().rec.asks.len(), asks, "no chooser while sending");
    r.engine.release();
    r.until(|c| c.batch.is_none());
}

#[test]
fn moves_reorder_the_rows_and_announce_the_position() {
    let mut r = rig(false);
    r.add(&["a", "b", "c"]);
    r.c.select(&[0]);
    r.c.command(CommandId::MoveDown);
    assert_eq!(r.c.view().names(), ["b", "a", "c"]);
    r.c.command(CommandId::MoveToBottom);
    assert_eq!(r.c.view().names(), ["b", "c", "a"]);
    r.c.command(CommandId::MoveUp);
    assert_eq!(r.c.view().names(), ["b", "a", "c"]);
    assert_eq!(r.c.view().selection, [1]);
    assert!(matches!(
        r.c.view().rec.requests.last(),
        Some(Request::Announce(t)) if t == "Moved to 2 of 3"
    ));
}

#[test]
fn a_removal_replaces_the_add_count_and_the_move_announcement() {
    let mut r = rig(false);
    r.add(&["a", "b", "c"]);
    assert_eq!(r.c.view().rec.status, "Added 3 files");
    r.c.select(&[0]);
    r.c.command(CommandId::MoveDown);
    // A frontend shows the announcement on the status line.
    r.c.view_mut().rec.status = "Moved to 2 of 3".into();
    r.c.select(&[1]);
    r.c.command(CommandId::RemoveSelected);
    assert_eq!(r.c.view().rec.status, "Removed 1 file");
    r.c.select(&[0, 1]);
    r.c.command(CommandId::DeleteRows);
    assert!(r.c.view().names().is_empty());
    assert_eq!(r.c.view().rec.status, "Ready");
}

#[test]
fn copy_details_and_show_in_folder_name_the_selected_row() {
    let mut r = rig(false);
    r.add(&["a", "b"]);
    r.c.select(&[1]);
    r.c.command(CommandId::CopyDetails);
    assert!(matches!(
        r.c.view().rec.requests.last(),
        Some(Request::CopyText(t)) if t.starts_with('b')
    ));
    r.c.command(CommandId::ShowInFolder);
    let expected = r.dir.path().join("src").join("b");
    assert!(matches!(
        r.c.view().rec.requests.last(),
        Some(Request::ShowInFolder(p)) if *p == expected
    ));
}

#[test]
fn copied_details_add_the_recent_log_lines_naming_the_row() {
    let mut r = rig(false);
    r.add(&["b", "bb"]);
    r.c.select(&[0]);
    let row = r.c.single().unwrap();
    let details = super::rows::details(row);
    let mut log: Vec<String> = vec![
        "192.0.2.1:7655: sending 01ab b (5 bytes)".into(),
        "192.0.2.1:7655: sending 02cd bb (5 bytes)".into(),
        "fingerprint 1a2b".into(),
    ];
    log.extend((0..30).map(|i| format!("/src/b: retry {i}")));
    let text = super::rows::copied_details(row, &log);
    let (head, tail) = text.split_once("\n\nRecent log lines:\n").unwrap();
    assert_eq!(head, details);
    let lines: Vec<&str> = tail.lines().collect();
    assert_eq!(lines.len(), super::rows::COPIED_LOG_LINES);
    assert_eq!(lines.first(), Some(&"/src/b: retry 10"));
    assert_eq!(lines.last(), Some(&"/src/b: retry 29"));
    // No line naming the row: the details alone.
    assert_eq!(super::rows::copied_details(row, &log[1..3]), details);
}

#[test]
fn a_failed_test_connection_names_the_reason() {
    let mut engine = Arc::try_unwrap(FakeEngine::new(false))
        .ok()
        .expect("one owner");
    engine.test_result = Err("connection refused".into());
    let mut r = bare_with(Arc::new(engine), |_| {});
    let (key, _) = key_file(r.dir.path());
    r.c.set_host("receiver.example.test");
    r.c.set_key_file(Some(key));
    r.settle();
    r.c.command(CommandId::TestConnection);
    assert_eq!(
        r.c.view().rec.status,
        "Connecting to receiver.example.test:7655"
    );
    r.settle();
    assert_eq!(
        r.c.view().rec.status,
        "Test Connection failed: connection refused"
    );
}

#[test]
fn a_canceled_add_drops_its_rows_and_removes_its_text_file() {
    let mut r = rig(false);
    let path = r.dir.path().join("canceled.txt");
    std::fs::write(&path, b"text").unwrap();
    let item = Item::new(path.clone(), "canceled.txt".into()).unwrap();
    let stale = r.c.op_gen.wrapping_add(1);
    r.c.handle(SendMsg::Added(Add {
        seq: Some(stale),
        at: None,
        rows: vec![(item, 4, Source::Text(path.clone()))],
        errors: Vec::new(),
        done: 0,
    }));
    assert!(r.c.view().rows.is_empty());
    assert!(gone(&path), "the text file goes with the canceled add");
}

/// Polls up to 10 s for `path` to be removed by a worker that shows no busy
/// state.
fn gone(path: &std::path::Path) -> bool {
    let start = std::time::Instant::now();
    while path.exists() {
        if start.elapsed() > Duration::from_secs(10) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    true
}

fn text_file(dir: &std::path::Path, name: &str, modified: SystemTime) -> PathBuf {
    let dir = dir.join(super::actions::TEXT_DIR);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let f = std::fs::File::create(&path).unwrap();
    f.set_modified(modified).unwrap();
    path
}

#[test]
fn startup_removes_text_files_older_than_the_start() {
    let hour = Duration::from_secs(3600);
    let mut paths = Vec::new();
    let _r = bare_with(FakeEngine::new(false), |s| {
        let now = SystemTime::now();
        paths.push(text_file(&s.settings.dir, "old.txt", now - hour));
        paths.push(text_file(&s.settings.dir, "new.txt", now + hour));
    });
    assert!(gone(&paths[0]), "a file left by an earlier run is removed");
    assert!(paths[1].exists(), "a file newer than the start is kept");
}
