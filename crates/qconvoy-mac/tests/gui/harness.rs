//! What every display case shares: temp directories, the run-loop pump and
//! the waits on an effect, the Receive fixture, key files, sheets.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2_app_kit::{NSView, NSWindow};
use qconvoy_app::fields::{ReceiveFields, SendFields};
use qconvoy_app::keymap::Program;
use qconvoy_app::launch::{Mode, Settings};
use qconvoy_mac::receive::{self, App};
use qconvoy_mac::sys;
use qconvoy_proto::key::Psk;

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A temp directory removed on drop.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(tag: &str) -> TempDir {
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir =
            std::env::temp_dir().join(format!("qconvoy-mac-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// Explicit-mode settings in this directory.
    pub fn settings(&self) -> Settings {
        Settings {
            mode: Mode::Explicit,
            dir: self.0.join("settings"),
            install_dir: self.0.join("install"),
        }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A releases API that answers only after [`HeldFetch::release`], or 10 s.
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

/// Runs the run loop until `done` holds or `bound` passes; true when it
/// held.
pub fn pump_until(bound: Duration, done: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < bound {
        sys::pump_once(Duration::from_millis(5));
        if done() {
            return true;
        }
    }
    done()
}

pub fn pump(d: Duration) {
    pump_until(d, || false);
}

/// The bound of a wait on an effect the window produces.
pub const WAIT: Duration = Duration::from_secs(30);

/// Runs the run loop until `check` passes; past [`WAIT`], fails with its
/// last error.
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

/// `Ok` when `got` equals `want`.
pub fn equals<T: PartialEq + std::fmt::Debug>(got: T, want: T, what: &str) -> Result<(), String> {
    if got == want {
        Ok(())
    } else {
        Err(format!("{what} is {got:?}, not {want:?}"))
    }
}

/// Runs the run loop until a block queued now on the main queue runs, after
/// every block queued before it; false past [`WAIT`]. For a `Drop`, which
/// must not panic.
pub fn drained() -> bool {
    let ran = Rc::new(Cell::new(false));
    let set = Rc::clone(&ran);
    qconvoy_mac::wake::later(move || set.set(true));
    pump_until(WAIT, || ran.get())
}

/// [`drained`], failing past [`WAIT`]: every task a step queued has run.
pub fn drain() {
    assert!(drained(), "the marker block did not run within {WAIT:?}");
}

/// Waits until `view` is drawn in Dark when `dark`, else in Light, then
/// drains.
pub fn wait_theme(view: &NSView, dark: bool) {
    wait_for(|| holds(sys::is_dark(view), dark, "the view's Dark appearance"));
    drain();
}

/// Waits until the zoom is `percent`, then drains.
pub fn wait_zoom(percent: u16) {
    wait_for(|| equals(qconvoy_mac::widgets::zoom(), percent, "the zoom"));
    drain();
}

/// Drains a new window's startup tasks. The frame starts the watchdog from
/// a task that its first queued task queues, so it takes two drains.
fn settle() {
    drain();
    drain();
}

/// Runs the run loop for `d` and returns its longest single turn.
pub fn slowest_turn(d: Duration) -> Duration {
    let start = Instant::now();
    let mut slowest = Duration::ZERO;
    while start.elapsed() < d {
        let t = Instant::now();
        sys::pump_once(Duration::from_millis(0));
        slowest = slowest.max(t.elapsed());
        std::thread::sleep(Duration::from_millis(2));
    }
    slowest
}

/// The UI task bound, asserted in a release build only.
pub const TASK_BOUND: Duration = Duration::from_millis(100);

pub fn tooltip(v: &objc2_app_kit::NSView) -> String {
    v.toolTip().map(|t| t.to_string()).unwrap_or_default()
}

pub fn text(f: &objc2_app_kit::NSTextField) -> String {
    f.stringValue().to_string()
}

/// A shown Receive window over settings in a temp directory.
pub struct Fixture {
    pub dir: TempDir,
    pub app: Rc<App>,
}

pub fn fixture(tag: &str) -> Fixture {
    fixture_with(tag, |_| {})
}

/// A shown Receive window over settings `edit` changes first.
pub fn fixture_with(
    tag: &str,
    edit: impl FnOnce(&mut qconvoy_app::Startup<ReceiveFields>),
) -> Fixture {
    let dir = TempDir::new(tag);
    let mut startup = qconvoy_app::load::<ReceiveFields>(Program::Receive, dir.settings());
    startup.runtime = qconvoy_mac::lifecycle::runtime();
    edit(&mut startup);
    let app = receive::build(startup);
    settle();
    Fixture { dir, app }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        end_sheets(&self.app.frame.window);
        self.app.frame.quit();
        self.app.frame.window.orderOut(None);
        drained();
    }
}

/// A shown Send window over settings in a temp directory.
pub struct SendFixture {
    pub dir: TempDir,
    pub app: Rc<qconvoy_mac::send::App>,
}

pub fn send_fixture(tag: &str) -> SendFixture {
    send_fixture_with(tag, |_| {})
}

/// A shown Send window over settings `edit` changes first.
pub fn send_fixture_with(
    tag: &str,
    edit: impl FnOnce(&mut qconvoy_app::Startup<SendFields>),
) -> SendFixture {
    let dir = TempDir::new(tag);
    let mut startup = qconvoy_app::load::<SendFields>(Program::Send, dir.settings());
    startup.runtime = qconvoy_mac::lifecycle::runtime();
    edit(&mut startup);
    let app = qconvoy_mac::send::build(startup);
    settle();
    SendFixture { dir, app }
}

impl SendFixture {
    /// Queues files named `names` and waits for their rows.
    pub fn add_rows(&self, names: &[&str]) {
        let files: Vec<PathBuf> = names
            .iter()
            .map(|n| {
                let p = self.dir.path().join(n);
                std::fs::write(&p, n.as_bytes()).unwrap();
                p
            })
            .collect();
        let want = self.rows() + files.len();
        self.app
            .frame
            .shell
            .with("test-add", |c| c.add_paths(files, None));
        assert!(pump_until(Duration::from_secs(5), || self.rows() == want));
    }

    /// The rows the view shows.
    pub fn rows(&self) -> usize {
        usize::try_from(self.app.w.table.numberOfRows()).unwrap_or(0)
    }

    /// The names of the rows, in order.
    pub fn names(&self) -> Vec<String> {
        self.app
            .w
            .rows
            .borrow()
            .iter()
            .map(|r| r.name.clone())
            .collect()
    }
}

impl Drop for SendFixture {
    fn drop(&mut self) {
        end_sheets(&self.app.frame.window);
        self.app.frame.quit();
        self.app.frame.window.orderOut(None);
        drained();
    }
}

/// A key file with a fixed test key.
pub fn key_file(dir: &Path) -> PathBuf {
    let path = dir.join("test.key");
    qconvoy_core::keyfile::write_key_file(&path, &Psk::from_bytes([0x5a; 32])).unwrap();
    path
}

/// The sheet on `window` once one shows within 2 s.
pub fn sheet(window: &NSWindow) -> Option<Retained<NSWindow>> {
    pump_until(Duration::from_secs(2), || window.attachedSheet().is_some());
    window.attachedSheet()
}

/// Ends every sheet on `window`, nested ones first, waiting for each to
/// detach and for the tasks its end queued. Does not panic: a `Drop` calls
/// it.
pub fn end_sheets(window: &NSWindow) {
    while let Some(s) = window.attachedSheet() {
        end_sheets(&s);
        window.endSheet(&s);
        pump_until(WAIT, || {
            window
                .attachedSheet()
                .is_none_or(|a| Retained::as_ptr(&a) != Retained::as_ptr(&s))
        });
        drained();
    }
}

/// The title of the bold first row of a sheet built by `dialogs::Sheet`,
/// or the window title.
pub fn sheet_title(sheet: &NSWindow) -> String {
    sheet.title().to_string()
}

/// A free loopback port.
pub fn free_port() -> u16 {
    let l = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
    l.local_addr().unwrap().port()
}

/// A held update check's fetch.
pub fn held_fetch() -> Arc<HeldFetch> {
    Arc::default()
}

/// Writes `png` as `name` under `QCONVOY_SHOTS` when it is set.
pub fn save_shot(name: &str, png: Option<Vec<u8>>) {
    let Some(dir) = std::env::var_os("QCONVOY_SHOTS") else {
        return;
    };
    let dir = PathBuf::from(dir).join("macos");
    std::fs::create_dir_all(&dir).unwrap();
    match png {
        Some(bytes) => std::fs::write(dir.join(format!("{name}.png")), bytes).unwrap(),
        None => println!("gui: no screenshot of {name}"),
    }
}
