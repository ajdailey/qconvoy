//! Controller tests of the Receive choosers, key file failures, Receive at
//! Startup without a key and with a failed start, a stop that leaves threads
//! running, the log cap, the palette and the message `Debug` form.

use std::sync::atomic::Ordering;

use qconvoy_core::escape;
use qconvoy_core::workers::StillRunning;

use super::log::MAX_LOG;
use super::tests::{build, build_with, rig};
use super::{ReceiveControl, ReceiveMsg, State};
use crate::connection::Connection::{Failed, Idle, Pending};
use crate::fields::ReceiveFields;
use crate::keymap::{CommandId, KeyForm};
use crate::palette::Target;
use crate::profiles::ProfileId;
use crate::testkit::{FakeReceiver, TempDir, key_file, pump, startup};
use crate::view::{Answer, Ask, FileKind};

fn last_ask(r: &super::tests::Rig) -> Option<Ask> {
    r.c.view().rec.asks.last().map(|(_, a)| a.clone())
}

#[test]
fn browse_opens_the_field_chooser_and_sets_the_field() {
    let mut r = rig();
    let staging = r.dir.path().join("staging");
    let landing = r.dir.path().join("landing");
    let key = r.dir.path().join("other.key");
    let psk = qconvoy_proto::key::Psk::from_bytes([9; 32]);
    qconvoy_core::keyfile::write_key_file(&key, &psk).unwrap();
    for (control, kind, path) in [
        (ReceiveControl::BrowseLanding, FileKind::Directory, &landing),
        (ReceiveControl::BrowseStaging, FileKind::Directory, &staging),
        (ReceiveControl::BrowseKey, FileKind::Key, &key),
    ] {
        r.c.browse(control);
        assert_eq!(last_ask(&r), Some(Ask::Open(kind)), "{control:?}");
        let id = r.c.view().rec.last_ask();
        r.c.answer(id, Answer::Path(path.clone()));
    }
    r.settle();
    let f = &r.c.view().fields;
    assert_eq!(f.landing_dir.as_ref(), Some(&landing));
    assert_eq!(f.staging_dir.as_ref(), Some(&staging));
    assert_eq!(f.key_file.as_ref(), Some(&key));
    let shown = r.c.view().rec.fingerprint.clone();
    assert_eq!(shown, Some(psk.fingerprint().to_string()));

    let asks = r.c.view().rec.asks.len();
    r.c.browse(ReceiveControl::Receive);
    assert_eq!(r.c.view().rec.asks.len(), asks, "not a chooser control");
    r.c.command(CommandId::Receive);
    r.settle();
    assert!(r.c.receiving());
    r.c.browse(ReceiveControl::BrowseLanding);
    assert_eq!(
        r.c.view().rec.asks.len(),
        asks,
        "fields lock while receiving"
    );
}

#[test]
fn receive_at_startup_gives_up_when_the_key_read_fails() {
    let dir = TempDir::new("recv");
    let missing = dir.path().join("missing.key");
    let mut s = startup::<ReceiveFields>(dir.path());
    s.prefs.receive_at_startup = true;
    let fields = ReceiveFields {
        landing_dir: Some(dir.path().join("in")),
        key_file: Some(missing.clone()),
        ..ReceiveFields::default()
    };
    s.profiles
        .add(ProfileId::fresh().unwrap(), "Here", fields)
        .unwrap();
    let mut r = build(dir, s);
    let status = r.c.view().rec.status.clone();
    assert!(status.contains(&escape::path(&missing)), "{status}");
    let (key, _) = key_file(r.dir.path());
    r.c.set_key_file(Some(key));
    r.settle();
    assert!(!r.c.receiving(), "a later key does not start the receiver");
    assert_eq!(r.engine.starts.load(Ordering::SeqCst), 0);
}

#[test]
fn receive_at_startup_announces_a_failed_start() {
    let dir = TempDir::new("recv");
    let (key, _) = key_file(dir.path());
    let mut s = startup::<ReceiveFields>(dir.path());
    s.prefs.receive_at_startup = true;
    let fields = ReceiveFields {
        landing_dir: Some(dir.path().join("in")),
        key_file: Some(key),
        ..ReceiveFields::default()
    };
    s.profiles
        .add(ProfileId::fresh().unwrap(), "Here", fields)
        .unwrap();
    let engine = FakeReceiver::new();
    engine.fail.store(true, Ordering::SeqCst);
    let mut r = build_with(dir, s, engine);
    // The start's result arrives after the controller settles.
    pump(&r.d, &mut r.c, super::ReceiveController::handle, |c| {
        c.view().rec.connection.len() == 3
    });
    assert_eq!(r.engine.starts.load(Ordering::SeqCst), 1);
    assert_eq!(
        r.c.view().rec.connection,
        [(Idle, false), (Pending, true), (Failed, true)]
    );
}

#[test]
fn key_file_writes_that_fail_name_the_path() {
    let mut r = rig();
    // The parent is a file, so the write fails on every platform.
    let plain = r.dir.path().join("plain");
    std::fs::write(&plain, b"").unwrap();
    let bad = plain.join("k.key");
    let before = r.c.view().rec.fingerprint.clone();
    for command in [CommandId::GenerateKey, CommandId::ExportKey] {
        r.c.command(command);
        let id = r.c.view().rec.last_ask();
        r.c.answer(id, Answer::Path(bad.clone()));
        r.settle();
        let status = r.c.view().rec.status.clone();
        assert!(
            status.starts_with(&escape::path(&bad)),
            "{command:?}: {status}"
        );
    }
    assert_eq!(r.c.view().rec.fingerprint, before, "the key in use is kept");
}

#[test]
fn a_stop_that_leaves_threads_running_names_them() {
    let mut r = rig();
    r.c.command(CommandId::Receive);
    r.settle();
    r.c.command(CommandId::Stop);
    let State::Stopping { seq } = r.c.state else {
        panic!("stopping");
    };
    r.c.handle(ReceiveMsg::Stopped {
        seq,
        result: Err(StillRunning(vec!["accept".into(), "landing".into()])),
    });
    assert_eq!(r.c.view().rec.status, "accept, landing");
    assert!(matches!(r.c.state, State::Stopped));
    r.settle();
    assert_eq!(
        r.c.view().rec.status,
        "accept, landing",
        "the later result is dropped"
    );
}

#[test]
fn the_log_drops_its_oldest_row_at_the_cap() {
    let mut r = rig();
    for n in 0..=MAX_LOG {
        r.landed(&format!("f{n}"), None);
    }
    let rows = &r.c.view().received;
    assert_eq!(rows.len(), MAX_LOG);
    assert_eq!(rows[0].name, "f1");
    assert_eq!(rows[MAX_LOG - 1].name, format!("f{MAX_LOG}"));
    assert_eq!(r.c.log().rows().len(), MAX_LOG);
}

#[test]
fn a_palette_profile_entry_switches_the_profile() {
    let mut r = rig();
    for name in ["A", "B"] {
        r.c.command(CommandId::SaveProfileAs);
        let id = r.c.view().rec.last_ask();
        r.c.answer(id, Answer::Text(name.into()));
    }
    let entries = r.c.palette(KeyForm::Gtk);
    let a = entries
        .iter()
        .find(|e| e.target == Target::Profile(0))
        .expect("an entry per profile");
    assert_eq!(a.name, "Receive: A");
    r.c.run_entry(Target::Profile(0));
    assert_eq!(r.c.view().rec.profiles.1, Some(0));
    r.c.run_entry(Target::Command(CommandId::Receive));
    r.settle();
    assert!(!r.c.receiving(), "disabled while the profile's key is read");
    r.c.run_entry(Target::Command(CommandId::Receive));
    r.settle();
    assert!(r.c.receiving());
}

#[test]
fn message_debug_shows_the_variant_only() {
    let (_, psk) = key_file(TempDir::new("dbg").path());
    let fingerprint = psk.fingerprint().to_string();
    let msg = ReceiveMsg::KeyRead {
        seq: 1,
        result: Ok(crate::KeyInfo { psk, fingerprint }),
    };
    assert_eq!(format!("{msg:?}"), "KeyRead");
    let msg = ReceiveMsg::KeyExported(Err("x".into()));
    assert_eq!(format!("{msg:?}"), "KeyExported");
}
