//! Fakes for controller tests: views that record every call and fail off
//! the UI thread or after dispose, scripted engines, temp directories.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::disallowed_methods)]

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use qconvoy_core::cancel::CancelToken;
use qconvoy_core::receiver::ReceiverSettings;
use qconvoy_core::sender::{Item, ItemOutcome};
use qconvoy_core::settings::{Mode, Settings};
use qconvoy_core::workers::Workers;
use qconvoy_proto::key::Psk;

use crate::connection::Connection;
use crate::dispatch::ManualDispatcher;
use crate::enablement::Enabled;
use crate::fields::{Fields, ReceiveFields, SendFields};
use crate::keymap::CommandId;
use crate::prefs::Theme;
use crate::receive::engine::{OnReceived, OnTransfers, ReceiveEngine, Started};
use crate::receive::{LocalTime, ReceiveControl, ReceivedRow};
use crate::send::engine::{Delivery, OnProgress, Progress, SendEngine};
use crate::send::{RowView, SendControl, change};
use crate::view::{Ask, AskId, ReceiveView, Request, SendView, WindowView};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A fresh directory removed by `Drop`.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(tag: &str) -> TempDir {
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir =
            std::env::temp_dir().join(format!("qconvoy-app-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let removed = std::fs::remove_dir_all(&self.0);
        if !std::thread::panicking() {
            removed.unwrap();
        }
    }
}

/// An item over one shared file, offered as `name`.
pub fn item(name: &str) -> Item {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    let path = FILE.get_or_init(|| {
        let p = std::env::temp_dir().join(format!("qconvoy-app-item-{}", std::process::id()));
        std::fs::write(&p, b"x").unwrap();
        p
    });
    let mut i = Item::new(path.clone(), String::new()).unwrap();
    i.name = name.to_string();
    i
}

/// Explicit-mode settings in `dir`.
pub fn settings(dir: &Path) -> Settings {
    Settings {
        mode: Mode::Explicit,
        dir: dir.to_path_buf(),
        install_dir: dir.join("install"),
    }
}

/// A releases API answering with a set body; tests make no outbound call.
pub struct FakeFetch(pub Mutex<Result<Vec<u8>, String>>);

impl FakeFetch {
    /// A fake answering `body`.
    pub fn new(body: Result<&str, &str>) -> Arc<FakeFetch> {
        let body = body.map(|b| b.as_bytes().to_vec()).map_err(str::to_string);
        Arc::new(FakeFetch(Mutex::new(body)))
    }
}

impl crate::update::Fetch for FakeFetch {
    fn get(&self, _url: &str, _limit: u64) -> Result<Vec<u8>, String> {
        self.0.lock().unwrap().clone()
    }
}

/// A startup with no files read and a releases API that fails.
pub fn startup<F: Fields>(dir: &Path) -> crate::Startup<F> {
    crate::Startup {
        settings: settings(dir),
        prefs: crate::prefs::Prefs::default(),
        profiles: crate::profiles::Profiles::default(),
        fetch: FakeFetch::new(Err("no network in tests")),
        runtime: crate::about::Runtime::default(),
    }
}

/// Fails a view call off the UI thread or after dispose.
pub struct Guard {
    ui: ThreadId,
    disposed: bool,
}

impl Guard {
    fn new() -> Guard {
        Guard {
            ui: std::thread::current().id(),
            disposed: false,
        }
    }

    fn check(&self) {
        assert!(!self.disposed, "view call after dispose");
        assert_eq!(
            std::thread::current().id(),
            self.ui,
            "view call off the UI thread"
        );
    }
}

/// What both fake views record.
pub struct Recorder {
    guard: Guard,
    pub busy: bool,
    pub status: String,
    /// Each indicator state shown, with its announce flag.
    pub connection: Vec<(Connection, bool)>,
    pub theme: Option<Theme>,
    pub zoom: u16,
    pub profiles: (Vec<String>, Option<usize>),
    pub fingerprint: Option<String>,
    pub commands: BTreeMap<CommandId, (Enabled, Option<bool>)>,
    pub asks: Vec<(AskId, Ask)>,
    pub requests: Vec<Request>,
}

impl Recorder {
    fn new() -> Recorder {
        Recorder {
            guard: Guard::new(),
            busy: false,
            status: String::new(),
            connection: Vec::new(),
            theme: None,
            zoom: 0,
            profiles: (Vec::new(), None),
            fingerprint: None,
            commands: BTreeMap::new(),
            asks: Vec::new(),
            requests: Vec::new(),
        }
    }

    pub fn dispose(&mut self) {
        self.guard.disposed = true;
    }

    /// The id of the last dialog opened.
    pub fn last_ask(&self) -> AskId {
        self.asks.last().expect("a dialog").0
    }
}

macro_rules! window_view {
    ($t:ty) => {
        impl WindowView for $t {
            fn set_busy(&mut self, busy: bool) {
                self.rec.guard.check();
                self.rec.busy = busy;
            }
            fn set_status(&mut self, text: &str) {
                self.rec.guard.check();
                self.rec.status = text.to_string();
            }
            fn set_connection(&mut self, state: Connection, announce: bool) {
                self.rec.guard.check();
                self.rec.connection.push((state, announce));
            }
            fn set_theme(&mut self, theme: Theme) {
                self.rec.guard.check();
                self.rec.theme = Some(theme);
            }
            fn set_zoom(&mut self, percent: u16) {
                self.rec.guard.check();
                self.rec.zoom = percent;
            }
            fn set_profiles(&mut self, names: &[String], selected: Option<usize>) {
                self.rec.guard.check();
                self.rec.profiles = (names.to_vec(), selected);
            }
            fn set_fingerprint(&mut self, text: Option<&str>) {
                self.rec.guard.check();
                self.rec.fingerprint = text.map(str::to_string);
            }
            fn set_commands(&mut self, states: &[(CommandId, Enabled, Option<bool>)]) {
                self.rec.guard.check();
                self.rec
                    .commands
                    .extend(states.iter().map(|(c, e, k)| (*c, (*e, *k))));
            }
            fn ask(&mut self, id: AskId, ask: Ask) {
                self.rec.guard.check();
                self.rec.asks.push((id, ask));
            }
            fn request(&mut self, request: Request) {
                self.rec.guard.check();
                self.rec.requests.push(request);
            }
        }
    };
}

/// A recording [`SendView`].
pub struct FakeSend {
    pub rec: Recorder,
    pub fields: SendFields,
    pub rows: Vec<RowView>,
    pub selection: Vec<usize>,
    pub details: String,
    pub controls: BTreeMap<SendControl, Enabled>,
    /// Control states passed so far, over every call.
    pub passed: usize,
}

impl FakeSend {
    pub fn new() -> FakeSend {
        FakeSend {
            rec: Recorder::new(),
            fields: SendFields::default(),
            rows: Vec::new(),
            selection: Vec::new(),
            details: String::new(),
            controls: BTreeMap::new(),
            passed: 0,
        }
    }

    pub fn names(&self) -> Vec<String> {
        self.rows.iter().map(|r| r.name.clone()).collect()
    }

    pub fn statuses(&self) -> Vec<String> {
        self.rows.iter().map(|r| r.status.clone()).collect()
    }
}

window_view!(FakeSend);

impl SendView for FakeSend {
    fn set_fields(&mut self, fields: &SendFields) {
        self.rec.guard.check();
        self.fields = fields.clone();
    }
    fn rows_inserted(&mut self, at: usize, rows: &[RowView]) {
        self.rec.guard.check();
        self.rows.splice(at..at, rows.iter().cloned());
    }
    fn rows_removed(&mut self, ranges: &[Range<usize>]) {
        self.rec.guard.check();
        change::remove(&mut self.rows, ranges);
    }
    fn rows_moved(&mut self, order: &[Range<usize>]) {
        self.rec.guard.check();
        change::reorder(&mut self.rows, order);
    }
    fn set_row(&mut self, index: usize, row: &RowView) {
        self.rec.guard.check();
        self.rows[index] = row.clone();
    }
    fn set_selection(&mut self, rows: &[usize]) {
        self.rec.guard.check();
        self.selection = rows.to_vec();
    }
    fn set_details(&mut self, text: &str) {
        self.rec.guard.check();
        self.details = text.to_string();
    }
    fn set_controls(&mut self, states: &[(SendControl, Enabled)]) {
        self.rec.guard.check();
        self.passed = self.passed.saturating_add(states.len());
        self.controls.extend(states.iter().copied());
    }
}

/// A recording [`ReceiveView`].
pub struct FakeReceive {
    pub rec: Recorder,
    pub fields: ReceiveFields,
    pub received: Vec<ReceivedRow>,
    pub controls: BTreeMap<ReceiveControl, Enabled>,
    /// Every Allow from error rendered, in order.
    pub allow_errors: Vec<Option<String>>,
}

impl FakeReceive {
    pub fn new() -> FakeReceive {
        FakeReceive {
            rec: Recorder::new(),
            fields: ReceiveFields::default(),
            received: Vec::new(),
            controls: BTreeMap::new(),
            allow_errors: Vec::new(),
        }
    }
}

window_view!(FakeReceive);

impl ReceiveView for FakeReceive {
    fn set_fields(&mut self, fields: &ReceiveFields) {
        self.rec.guard.check();
        self.fields = fields.clone();
    }
    fn received_added(&mut self, row: &ReceivedRow) {
        self.rec.guard.check();
        self.received.push(row.clone());
    }
    fn received_removed(&mut self, ids: &[u64]) {
        self.rec.guard.check();
        self.received.retain(|r| !ids.contains(&r.id));
    }
    fn set_controls(&mut self, states: &[(ReceiveControl, Enabled)]) {
        self.rec.guard.check();
        self.controls.extend(states.iter().copied());
    }
    fn set_allow_error(&mut self, error: Option<&str>) {
        self.rec.guard.check();
        self.allow_errors.push(error.map(str::to_string));
    }
}

/// A [`SendEngine`] that reports a delivery sending (or, without
/// `connects`, retrying), holds it until released, then returns the
/// outcome `outcome` picks; canceling the delivery's workers ends it with
/// the outcome `canceled` picks.
pub struct FakeEngine {
    pub held: (Mutex<bool>, Condvar),
    pub delivered: Mutex<Vec<String>>,
    pub active: AtomicUsize,
    pub outcome: fn(&Item) -> ItemOutcome,
    pub canceled: fn(&Item) -> ItemOutcome,
    pub test_result: Result<String, String>,
    pub connects: bool,
    /// After connecting, the delivery reports bytes sent.
    pub sends: bool,
    /// After connecting, the delivery reports a retry on the open session.
    pub retries_connected: bool,
    /// Before connecting, the delivery reports a source retry and waits
    /// for the release.
    pub retries_source: bool,
    /// Without `connects`: once released, the delivery starts its retry,
    /// connects and reports bytes sent.
    pub reconnects: bool,
}

impl FakeEngine {
    pub fn new(hold: bool) -> Arc<FakeEngine> {
        Arc::new(FakeEngine {
            held: (Mutex::new(hold), Condvar::new()),
            delivered: Mutex::new(Vec::new()),
            active: AtomicUsize::new(0),
            outcome: |i| ItemOutcome::Landed {
                name: i.name.clone(),
                earlier: false,
            },
            canceled: |_| ItemOutcome::Canceled,
            test_result: Ok("127.0.0.1:7655".into()),
            connects: true,
            sends: true,
            retries_connected: false,
            retries_source: false,
            reconnects: false,
        })
    }

    pub fn release(&self) {
        *self.held.0.lock().unwrap() = false;
        self.held.1.notify_all();
    }

    fn wait(&self, token: &CancelToken) -> bool {
        loop {
            if token.is_canceled() {
                return false;
            }
            let held = self.held.0.lock().unwrap();
            if !*held {
                return true;
            }
            drop(
                self.held
                    .1
                    .wait_timeout(held, Duration::from_millis(5))
                    .unwrap(),
            );
        }
    }
}

impl SendEngine for FakeEngine {
    fn deliver(&self, job: &Delivery<'_>, workers: &Workers, progress: OnProgress) -> ItemOutcome {
        self.delivered.lock().unwrap().push(job.item.name.clone());
        self.active.fetch_add(1, Ordering::SeqCst);
        if self.retries_source {
            progress(Progress::Retrying {
                why: "open: in use; retry in 1s".into(),
                connected: false,
                source: true,
            });
            if self.wait(workers.token()) {
                progress(Progress::RetryStarted);
            }
        }
        if self.connects {
            progress(Progress::Connected);
            if self.sends {
                progress(Progress::Done(0));
            }
        } else {
            progress(Progress::Retrying {
                why: "connection refused; retry in 1s".into(),
                connected: false,
                source: false,
            });
            if self.reconnects && self.wait(workers.token()) {
                progress(Progress::RetryStarted);
                progress(Progress::Connected);
                progress(Progress::Done(0));
            }
        }
        if self.retries_connected {
            progress(Progress::Retrying {
                why: "the receiver did not reply".into(),
                connected: true,
                source: false,
            });
        }
        let go = self.wait(workers.token());
        self.active.fetch_sub(1, Ordering::SeqCst);
        if go {
            (self.outcome)(job.item)
        } else {
            (self.canceled)(job.item)
        }
    }

    fn test(&self, _peer: &str, _psk: &Psk, token: &CancelToken) -> Result<String, String> {
        if self.wait(token) {
            self.test_result.clone()
        } else {
            Err("canceled".into())
        }
    }
}

/// A [`ReceiveEngine`] that starts one thread waiting for cancel and
/// reports `transfers` sessions; [`FakeReceiver::set_transfers`] reports a
/// change as the core receiver does.
pub struct FakeReceiver {
    pub fail: AtomicBool,
    pub transfers: Arc<AtomicUsize>,
    pub starts: AtomicUsize,
    /// The allow list of the last start.
    pub allow: Mutex<String>,
    on_transfers: Mutex<Option<OnTransfers>>,
}

impl FakeReceiver {
    pub fn new() -> Arc<FakeReceiver> {
        Arc::new(FakeReceiver {
            fail: AtomicBool::new(false),
            transfers: Arc::new(AtomicUsize::new(0)),
            starts: AtomicUsize::new(0),
            allow: Mutex::new(String::new()),
            on_transfers: Mutex::new(None),
        })
    }

    /// Sets the count and calls the started receiver's watcher.
    pub fn set_transfers(&self, n: usize) {
        self.transfers.store(n, Ordering::SeqCst);
        if let Some(f) = self.on_transfers.lock().unwrap().as_ref() {
            f();
        }
    }
}

impl ReceiveEngine for FakeReceiver {
    fn start(
        &self,
        settings: &ReceiverSettings,
        _psk: Psk,
        workers: &Workers,
        _on_received: OnReceived,
        on_transfers: OnTransfers,
    ) -> Result<Started, String> {
        self.starts.fetch_add(1, Ordering::SeqCst);
        *self.allow.lock().unwrap() = settings.allow.to_string();
        *self.on_transfers.lock().unwrap() = Some(on_transfers);
        if self.fail.load(Ordering::SeqCst) {
            return Err("bind failed".into());
        }
        workers
            .spawn("fake-accept", |token| {
                token.wait(Duration::from_secs(60));
            })
            .map_err(|e| e.to_string())?;
        let t = Arc::clone(&self.transfers);
        Ok(Started {
            address: settings.address,
            transfers: Arc::new(move || t.load(Ordering::SeqCst)),
        })
    }
}

/// Landing times as UTC milliseconds.
pub struct Utc;

impl LocalTime for Utc {
    fn format(&self, unix_ms: u64) -> String {
        format!("t{unix_ms}")
    }
}

/// Drains `d` into `ctl` until `done` holds or 10 s pass.
pub fn pump<C, M>(
    d: &ManualDispatcher<M>,
    ctl: &mut C,
    apply: fn(&mut C, M),
    done: impl Fn(&C) -> bool,
) {
    let start = Instant::now();
    while !done(ctl) {
        assert!(start.elapsed() < Duration::from_secs(10), "timed out");
        d.wait(Duration::from_millis(20));
        d.drain(|m| apply(ctl, m)).unwrap();
    }
}

/// A key file in `dir` and its key.
pub fn key_file(dir: &Path) -> (PathBuf, Psk) {
    let psk = Psk::from_bytes([7; 32]);
    let path = dir.join("peer.key");
    qconvoy_core::keyfile::write_key_file(&path, &psk).unwrap();
    (path, psk)
}
