use std::sync::Arc;
use std::sync::atomic::Ordering;

use qconvoy_core::records::LandedEntry;
use qconvoy_proto::id::MessageId;

use super::*;
use crate::dispatch::ManualDispatcher;
use crate::enablement::{Enabled, Reason};
use crate::fields::ReceiveFields;
use crate::profiles::ProfileId;
use crate::testkit::{FakeReceive, FakeReceiver, TempDir, Utc, key_file, pump, startup};
use crate::view::{Answer, Ask, Request};

pub(super) struct Rig {
    pub(super) d: Arc<ManualDispatcher<ReceiveMsg>>,
    pub(super) c: ReceiveController<FakeReceive>,
    pub(super) engine: Arc<FakeReceiver>,
    pub(super) dir: TempDir,
}

pub(super) fn build(dir: TempDir, s: crate::Startup<ReceiveFields>) -> Rig {
    build_with(dir, s, FakeReceiver::new())
}

/// [`build`] over `engine`.
pub(super) fn build_with(
    dir: TempDir,
    s: crate::Startup<ReceiveFields>,
    engine: Arc<FakeReceiver>,
) -> Rig {
    let d = Arc::new(ManualDispatcher::default());
    let post: Arc<dyn Dispatcher<ReceiveMsg>> = d.clone();
    let e: Arc<dyn ReceiveEngine> = engine.clone();
    let c = ReceiveController::new(FakeReceive::new(), s, post, e, Arc::new(Utc));
    let mut r = Rig { d, c, engine, dir };
    r.settle();
    r
}

pub(super) fn rig() -> Rig {
    let dir = TempDir::new("recv");
    let s = startup(dir.path());
    let mut r = build(dir, s);
    let (key, _) = key_file(r.dir.path());
    r.c.set_landing(Some(r.dir.path().join("in")));
    r.c.set_key_file(Some(key));
    r.settle();
    r
}

// Joins the workers before the temp directory goes.
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = self.c.base.tasks.close(std::time::Duration::from_secs(10));
    }
}

impl Rig {
    /// Pumps until no work runs and the view shows it. A worker lowers the
    /// busy count before it posts the busy message, so the live count can
    /// read zero while the view still renders the controls disabled as busy.
    pub(super) fn settle(&mut self) {
        pump(&self.d, &mut self.c, ReceiveController::handle, |c| {
            !c.base.busy() && !c.view().rec.busy && !c.base.saving()
        });
        self.d.drain(|m| self.c.handle(m)).unwrap();
    }

    pub(super) fn state(&self, control: ReceiveControl) -> Enabled {
        self.c.view().controls[&control]
    }

    pub(super) fn landed(&mut self, name: &str, peer: Option<&str>) {
        let entry = LandedEntry {
            id: MessageId::new_v7(1, [0; 10]),
            size: 3,
            landed_name: name.into(),
            landed_ms: 1234,
        };
        let path = self.dir.path().join("in").join(name);
        self.c.handle(ReceiveMsg::Received(Received {
            entry,
            path,
            peer: peer.map(|p| p.parse().unwrap()),
        }));
    }
}

#[test]
fn receive_is_enabled_by_address_landing_and_key() {
    let dir = TempDir::new("recv");
    let s = startup(dir.path());
    let mut r = build(dir, s);
    assert_eq!(r.state(ReceiveControl::Receive), Err(Reason::NoLanding));
    r.c.set_landing(Some(r.dir.path().join("in")));
    assert_eq!(r.state(ReceiveControl::Receive), Err(Reason::NoKey));
    r.c.set_bind("not an address");
    assert_eq!(r.state(ReceiveControl::Receive), Err(Reason::NoAddress));
    r.c.set_bind("127.0.0.1");
    let (key, _) = key_file(r.dir.path());
    r.c.set_key_file(Some(key));
    r.settle();
    assert_eq!(r.state(ReceiveControl::Receive), Ok(()));
    assert_eq!(r.state(ReceiveControl::Stop), Err(Reason::NotReceiving));
    assert_eq!(r.state(ReceiveControl::ExportKey), Ok(()));
}

#[test]
fn export_key_needs_a_loaded_key() {
    let dir = TempDir::new("recv");
    let s = startup(dir.path());
    let mut r = build(dir, s);
    assert_eq!(r.state(ReceiveControl::ExportKey), Err(Reason::NoKeyFile));
    let corrupt = r.dir.path().join("corrupt.key");
    std::fs::write(&corrupt, "not a key").unwrap();
    r.c.set_key_file(Some(corrupt));
    r.settle();
    assert_eq!(
        r.state(ReceiveControl::ExportKey),
        Err(Reason::KeyNotLoaded)
    );
    let asks = r.c.view().rec.asks.len();
    r.c.command(CommandId::ExportKey);
    assert_eq!(r.c.view().rec.asks.len(), asks, "no save dialog");
    let (key, _) = key_file(r.dir.path());
    r.c.set_key_file(Some(key));
    r.settle();
    assert_eq!(r.state(ReceiveControl::ExportKey), Ok(()));
}

#[test]
fn receive_and_stop_toggle_and_fields_lock_while_running() {
    let mut r = rig();
    r.c.command(CommandId::Receive);
    // The start worker may end before its result is handled, lowering the
    // busy count first; the field stays disabled either way.
    assert!(matches!(
        r.state(ReceiveControl::LandingField),
        Err(Reason::Busy | Reason::Starting)
    ));
    r.settle();
    assert!(r.c.receiving());
    assert_eq!(
        r.state(ReceiveControl::LandingField),
        Err(Reason::Receiving)
    );
    assert_eq!(r.state(ReceiveControl::Receive), Err(Reason::Receiving));
    assert_eq!(r.state(ReceiveControl::Stop), Ok(()));
    assert!(
        r.c.view()
            .rec
            .status
            .starts_with("Receiving on 0.0.0.0:7655")
    );
    r.c.command(CommandId::Stop);
    assert!(matches!(
        r.state(ReceiveControl::Receive),
        Err(Reason::Busy | Reason::Stopping)
    ));
    r.settle();
    assert_eq!(r.c.view().rec.status, "Stopped");
    assert_eq!(r.state(ReceiveControl::Receive), Ok(()));
}

#[test]
fn a_failed_start_reports_and_stops() {
    let mut r = rig();
    r.engine.fail.store(true, Ordering::SeqCst);
    r.c.command(CommandId::Receive);
    r.settle();
    assert!(!r.c.receiving());
    r.settle();
    assert_eq!(r.state(ReceiveControl::Receive), Ok(()));
}

#[test]
fn switching_profile_stops_the_receiver_and_asks_during_a_transfer() {
    let mut r = rig();
    r.c.command(CommandId::SaveProfileAs);
    let ask = r.c.view().rec.last_ask();
    r.c.answer(ask, Answer::Text("Here".into()));
    r.settle();
    r.c.command(CommandId::Receive);
    r.settle();
    r.engine.transfers.store(1, Ordering::SeqCst);
    r.c.switch_profile(0);
    assert!(r.c.receiving(), "a transfer asks first");
    assert!(matches!(
        r.c.view().rec.asks.last(),
        Some((_, Ask::Confirm { .. }))
    ));
    let ask = r.c.view().rec.last_ask();
    r.c.answer(ask, Answer::Canceled);
    assert!(r.c.receiving());
    r.c.switch_profile(0);
    let ask = r.c.view().rec.last_ask();
    r.c.answer(ask, Answer::Yes);
    assert!(!r.c.receiving());
    r.settle();
    r.c.command(CommandId::Receive);
    r.settle();
    r.engine.transfers.store(0, Ordering::SeqCst);
    let asks = r.c.view().rec.asks.len();
    r.c.switch_profile(0);
    assert_eq!(r.c.view().rec.asks.len(), asks, "no transfer: no question");
    assert!(!r.c.receiving());
    r.settle();
}

#[test]
fn the_received_log_rows_and_requests() {
    let mut r = rig();
    r.landed("a.txt", Some("192.0.2.7:50123"));
    r.landed("b\u{202e}.txt", None);
    let rows = &r.c.view().received;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].time, "t1234");
    assert_eq!(rows[0].from, "192.0.2.7:50123");
    assert_eq!(
        rows[1].from, "",
        "a landing finished at start has no sender"
    );
    assert_eq!(rows[1].name, "b\\u{202e}.txt", "peer names are escaped");
    let first = rows[0].id;
    assert_eq!(
        r.state(ReceiveControl::ShowInFolder),
        Err(Reason::NotOneRow)
    );
    r.c.select(&[first]);
    r.c.command(CommandId::ShowInFolder);
    r.c.command(CommandId::CopyPath);
    let want = r.dir.path().join("in").join("a.txt");
    let reqs = &r.c.view().rec.requests;
    assert!(
        reqs.iter()
            .any(|q| matches!(q, Request::ShowInFolder(p) if *p == want))
    );
    assert!(
        reqs.iter()
            .any(|q| matches!(q, Request::CopyText(t) if std::path::Path::new(t) == want))
    );
    r.c.command(CommandId::RemoveFromLog);
    assert_eq!(r.c.view().received.len(), 1);
    assert_eq!(
        r.state(ReceiveControl::RemoveFromLog),
        Err(Reason::NoSelection)
    );
}

#[test]
fn receive_at_startup_starts_once_the_key_is_read() {
    let dir = TempDir::new("recv");
    let (key, _) = key_file(dir.path());
    let mut s = startup::<ReceiveFields>(dir.path());
    s.prefs.receive_at_startup = true;
    let fields = ReceiveFields {
        landing_dir: Some(dir.path().join("in")),
        key_file: Some(key),
        ..ReceiveFields::default()
    };
    let id = ProfileId::fresh().unwrap();
    s.profiles.add(id, "Here", fields).unwrap();
    let mut r = build(dir, s);
    r.settle();
    assert!(r.c.receiving());
    assert_eq!(r.engine.starts.load(Ordering::SeqCst), 1);
    assert_eq!(
        r.c.view().rec.commands[&CommandId::ReceiveAtStartup].1,
        Some(true)
    );
}

#[test]
fn generate_and_export_key_write_owner_only_files() {
    let mut r = rig();
    r.c.command(CommandId::GenerateKey);
    let target = r.dir.path().join("new.key");
    let ask = r.c.view().rec.last_ask();
    r.c.answer(ask, Answer::Path(target.clone()));
    r.settle();
    assert_eq!(r.c.view().fields.key_file, Some(target.clone()));
    let generated = qconvoy_core::keyfile::read_key_file(&target).unwrap();
    assert!(generated.1.is_empty(), "owner only: {:?}", generated.1);
    let shown = r.c.view().rec.fingerprint.clone().unwrap();
    assert_eq!(shown, generated.0.fingerprint().to_string());
    r.c.command(CommandId::ExportKey);
    let copy = r.dir.path().join("copy.key");
    let ask = r.c.view().rec.last_ask();
    r.c.answer(ask, Answer::Path(copy.clone()));
    r.settle();
    assert_eq!(
        qconvoy_core::keyfile::read_key_file(&copy).unwrap().0,
        generated.0
    );
    r.c.command(CommandId::ExportKey);
    let ask = r.c.view().rec.last_ask();
    r.c.answer(ask, Answer::Path(copy));
    r.settle();
    assert!(
        r.c.view().rec.status.contains("exist"),
        "an existing file is not replaced"
    );
}

#[test]
fn the_indicator_follows_start_stop_and_a_failed_start() {
    use crate::connection::Connection::{Failed, Idle, Pending, Up};
    let mut r = rig();
    assert_eq!(r.c.view().rec.connection, [(Idle, false)]);
    r.c.command(CommandId::Receive);
    r.settle();
    r.c.command(CommandId::Stop);
    r.settle();
    assert_eq!(
        r.c.view().rec.connection[1..],
        [(Pending, true), (Up, true), (Idle, true)]
    );
    r.engine.fail.store(true, Ordering::SeqCst);
    r.c.command(CommandId::Receive);
    r.settle();
    assert_eq!(
        r.c.view().rec.connection[4..],
        [(Pending, true), (Failed, true)]
    );
    assert_eq!(r.c.view().rec.status, "bind failed");
    r.engine.fail.store(false, Ordering::SeqCst);
    // The failed start's run closes on a worker; Receive waits for it.
    pump(&r.d, &mut r.c, ReceiveController::handle, |c| {
        c.view().controls[&ReceiveControl::Receive].is_ok()
    });
    r.c.command(CommandId::Receive);
    r.settle();
    assert_eq!(
        r.c.view().rec.connection[6..],
        [(Pending, true), (Up, true)]
    );
}

#[test]
fn the_receiving_count_follows_each_session_change() {
    let mut r = rig();
    r.c.command(CommandId::Receive);
    r.settle();
    let address = r.c.address().unwrap().to_string();
    r.engine.set_transfers(2);
    r.landed("a.txt", None);
    r.settle();
    assert_eq!(r.c.view().rec.status, catalog::receiving(&address, 2));
    // The sessions end with no file landing after them.
    r.engine.set_transfers(1);
    r.engine.set_transfers(0);
    r.settle();
    assert_eq!(r.c.view().rec.status, catalog::receiving(&address, 0));
}

/// A controller over `s`, its workers joined by `close`.
fn controller(s: crate::Startup<ReceiveFields>) -> ReceiveController<FakeReceive> {
    let post: Arc<dyn Dispatcher<ReceiveMsg>> = Arc::new(ManualDispatcher::default());
    let e: Arc<dyn ReceiveEngine> = FakeReceiver::new();
    ReceiveController::new(FakeReceive::new(), s, post, e, Arc::new(Utc))
}

#[test]
fn close_saves_the_last_used_fields_and_the_next_launch_restores_them() {
    let dir = TempDir::new("recv-last");
    let mut c = controller(startup(dir.path()));
    let (key, psk) = key_file(dir.path());
    c.set_bind("127.0.0.1");
    c.set_port("7401");
    c.set_landing(Some(dir.path().join("in")));
    c.set_staging(Some(dir.path().join("stage")));
    c.base.fields.key_file = Some(key.clone());
    let want = c.base.fields.clone();
    assert!(c.close(Duration::from_secs(10)).is_clean());
    let settings = crate::testkit::settings(dir.path());
    let path = crate::prefs::path(&settings, Program::Receive);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains(psk.to_key_text().as_str()), "{text}");
    let again = controller(crate::load::<ReceiveFields>(Program::Receive, settings));
    assert_eq!(again.base.fields, want);
    assert_eq!(want.key_file, Some(key));
    assert!(again.close(Duration::from_secs(10)).is_clean());
    // A malformed value takes its default and keeps the others.
    std::fs::write(&path, "[last]\nport = \"x\"\nbind = \"127.0.0.1\"\n").unwrap();
    let settings = crate::testkit::settings(dir.path());
    let third = controller(crate::load::<ReceiveFields>(Program::Receive, settings));
    let fields = &third.base.fields;
    assert_eq!(fields.port, Some(crate::fields::DEFAULT_PORT));
    assert_eq!(fields.bind, Some(std::net::IpAddr::from([127, 0, 0, 1])));
    assert_eq!(fields.landing_dir, None);
    assert!(third.close(Duration::from_secs(10)).is_clean());
}

#[test]
fn a_successful_key_load_clears_the_key_error_it_supersedes() {
    let mut r = rig();
    let key = r.c.base.fields.key_file.clone();
    r.c.set_key_file(Some(r.dir.path().join("missing.key")));
    r.settle();
    assert!(r.c.view().rec.status.contains("missing.key"));
    r.c.set_key_file(key.clone());
    r.settle();
    assert!(r.c.view().rec.fingerprint.is_some());
    assert_eq!(r.c.view().rec.status, "Ready");
    r.c.set_key_file(Some(r.dir.path().join("missing.key")));
    r.settle();
    r.c.base.set_status(&mut r.c.view, "Other".into());
    r.c.set_key_file(key);
    r.settle();
    assert_eq!(r.c.view().rec.status, "Other");
}
