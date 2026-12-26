//! Fixtures for the Win32 cases: a temporary settings tree, a Receive or
//! Send window over it, a held update check, key files, the loop pump and
//! the process's worker threads.

use std::cell::{Cell, RefCell};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use qconvoy_app::Startup;
use qconvoy_app::fields::SendFields;
use qconvoy_app::fields::{Fields, ReceiveFields};
use qconvoy_app::keymap::Program;
use qconvoy_app::launch::{Mode, Settings};
use qconvoy_app::prefs::Theme;
use qconvoy_app::receive::ReceiveMsg;
use qconvoy_app::send::table::Source;
use qconvoy_core::receiver::Received;
use qconvoy_core::records::LandedEntry;
use qconvoy_core::sender::Item;
use qconvoy_proto::id::MessageId;
use qconvoy_proto::key::Psk;
use qconvoy_win::frame::{Frame, FrameController};
use qconvoy_win::receive::{self, App};
use qconvoy_win::send;
use qconvoy_win::sys::{process, window};

/// A directory removed on drop, retried while Windows holds a file in it.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(name: &str) -> TempDir {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("qconvoy-win-{name}-{}-{n}", std::process::id()));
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
        for _ in 0..50 {
            if std::fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// A releases API that answers only after [`HeldFetch::release`], or 10 s:
/// a manual update check holds a busy worker until then.
#[derive(Default)]
pub struct HeldFetch {
    released: Mutex<bool>,
    wake: Condvar,
}

impl HeldFetch {
    pub fn release(&self) {
        *self.released.lock().unwrap() = true;
        self.wake.notify_all();
    }
}

impl qconvoy_app::update::Fetch for HeldFetch {
    fn get(&self, _url: &str, _limit: u64) -> Result<Vec<u8>, String> {
        let released = self.released.lock().unwrap();
        let _held = self
            .wake
            .wait_timeout_while(released, Duration::from_secs(10), |r| !*r)
            .unwrap();
        Err("held by the test".into())
    }
}

/// A Receive window over a fresh settings tree.
pub struct Fixture {
    pub app: Rc<App>,
    pub fetch: Arc<HeldFetch>,
    pub dir: TempDir,
}

/// The startup of a fresh settings tree under `dir` with `theme`.
pub fn startup(dir: &Path, theme: Theme, fetch: Arc<HeldFetch>) -> Startup<ReceiveFields> {
    startup_of(Program::Receive, dir, theme, fetch)
}

/// The startup of `program` over a fresh settings tree under `dir`.
pub fn startup_of<F: Fields>(
    program: Program,
    dir: &Path,
    theme: Theme,
    fetch: Arc<HeldFetch>,
) -> Startup<F> {
    let settings = Settings {
        mode: Mode::Explicit,
        dir: dir.join("settings"),
        install_dir: dir.to_path_buf(),
    };
    std::fs::create_dir_all(&settings.dir).unwrap();
    let mut s = qconvoy_app::load::<F>(program, settings);
    s.prefs.theme = theme;
    s.fetch = fetch;
    s.runtime = qconvoy_win::frame::runtime();
    s
}

pub fn fixture(name: &str) -> Fixture {
    fixture_with(name, Theme::Light)
}

pub fn fixture_with(name: &str, theme: Theme) -> Fixture {
    let dir = TempDir::new(name);
    let fetch = Arc::new(HeldFetch::default());
    let app = receive::build(startup(dir.path(), theme, Arc::clone(&fetch)));
    drain(&app.frame);
    Fixture { app, fetch, dir }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.fetch.release();
        if self.app.frame.window.exists() {
            self.app.frame.window.close();
        }
        pump(Duration::from_millis(20));
    }
}

/// Handles window messages until `done` holds or `bound` passes; true when
/// it held.
pub fn pump_until(bound: Duration, done: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < bound {
        window::pump(qconvoy_win::sys::Hwnd::NONE, None);
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    done()
}

/// The bound of a wait on an effect the window produces.
pub const WAIT: Duration = Duration::from_secs(30);

/// Handles window messages until `check` passes; past [`WAIT`], fails with
/// its last error.
pub fn wait_for(check: impl Fn() -> Result<(), String>) {
    let last = RefCell::new(String::new());
    let passed = pump_until(WAIT, || check().map_err(|e| *last.borrow_mut() = e).is_ok());
    assert!(passed, "after {WAIT:?}: {}", last.borrow());
}

/// `Ok` when `got` is `want`.
pub fn holds(got: bool, want: bool, what: &str) -> Result<(), String> {
    if got == want {
        Ok(())
    } else {
        Err(format!("{what} is {got}, not {want}"))
    }
}

/// Handles window messages until a task queued now on `frame` runs, after
/// every task queued before it.
pub fn drain<C: FrameController>(frame: &Frame<C>) {
    let ran = Rc::new(Cell::new(false));
    let set = Rc::clone(&ran);
    frame.defer("test-marker", Box::new(move || set.set(true)));
    wait_for(|| holds(ran.get(), true, "the marker task run"));
}

pub fn pump(d: Duration) {
    pump_until(d, || false);
}

/// The QConvoy worker threads alive in this process.
pub fn worker_thread_names() -> Vec<String> {
    let ours = [
        "watchdog",
        "save-prefs",
        "save-profiles",
        "read-key",
        "log-file",
        "recv-start",
        "recv-stop",
        "update-check",
        "accept",
        "landing",
        "add-paths",
        "queue-text",
        "show-key",
        "write-key",
        "test-conn",
        "send-session",
        "remove-text",
        "view-render",
    ];
    let mut found: Vec<String> = process::thread_names()
        .into_iter()
        .filter(|n| {
            ours.iter()
                .any(|o| n == o || n.starts_with(&format!("{o}-")))
        })
        .collect();
    found.sort();
    found
}

/// A new owner-only key file in `dir`.
pub fn key_file(dir: &Path) -> PathBuf {
    let path = dir.join("receive.key");
    let key = qconvoy_core::clock::random_key().unwrap();
    qconvoy_core::keyfile::write_key_file(&path, &Psk::from_bytes(*key)).unwrap();
    path
}

/// A free loopback port: bound once, then released.
pub fn free_port() -> u16 {
    std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// A landing message for file `n`.
pub fn landed(dir: &Path, n: usize) -> ReceiveMsg {
    ReceiveMsg::Received(Received {
        entry: LandedEntry {
            id: MessageId([0; 16]),
            size: 1000,
            landed_name: format!("file-{n}.txt"),
            landed_ms: 1_795_900_442_000,
        },
        path: dir.join(format!("file-{n}.txt")),
        peer: Some(SocketAddr::from((Ipv4Addr::LOCALHOST, 40_000))),
    })
}

/// A Send window over a fresh settings tree.
pub struct SendFixture {
    pub app: Rc<send::App>,
    pub fetch: Arc<HeldFetch>,
    pub dir: TempDir,
}

pub fn send_fixture(name: &str) -> SendFixture {
    send_fixture_with(name, Theme::Light)
}

pub fn send_fixture_with(name: &str, theme: Theme) -> SendFixture {
    let dir = TempDir::new(name);
    let fetch = Arc::new(HeldFetch::default());
    let s = startup_of::<SendFields>(Program::Send, dir.path(), theme, Arc::clone(&fetch));
    let app = send::build(s);
    drain(&app.frame);
    SendFixture { app, fetch, dir }
}

impl Drop for SendFixture {
    fn drop(&mut self) {
        self.fetch.release();
        if self.app.frame.window.exists() {
            self.app.frame.window.close();
        }
        pump(Duration::from_millis(20));
    }
}

/// Files `names` in `dir`, each holding its name, as table rows.
pub fn send_rows(dir: &Path, names: &[&str]) -> Vec<(Item, u64, Source)> {
    names
        .iter()
        .map(|n| {
            let path = dir.join(n);
            std::fs::write(&path, n.as_bytes()).unwrap();
            let item = Item::new(path, (*n).to_string()).unwrap();
            (item, n.len() as u64, Source::File)
        })
        .collect()
}

/// The Send table's names in order.
pub fn row_names(app: &send::App) -> Vec<String> {
    app.rows.borrow().iter().map(|r| r.name.clone()).collect()
}

/// The text and mnemonic of each button and check box of `window`.
pub fn button_mnemonics(window: qconvoy_win::sys::Hwnd) -> Vec<(String, char)> {
    window
        .children()
        .into_iter()
        .filter(|c| c.class() == "Button")
        .filter_map(|c| {
            let text = c.text();
            qconvoy_app::keymap::mnemonic(&text).map(|m| (text, m))
        })
        .collect()
}

/// Fails when two buttons or check boxes of `window` share a mnemonic:
/// Alt and the letter would then move the focus between them instead of
/// pressing one.
pub fn assert_unique_mnemonics(window: qconvoy_win::sys::Hwnd, what: &str) {
    let mut seen: Vec<(String, char)> = Vec::new();
    for (text, m) in button_mnemonics(window) {
        if let Some((other, _)) = seen.iter().find(|(_, s)| *s == m) {
            panic!("{what}: {text} and {other} share {m}");
        }
        seen.push((text, m));
    }
}
