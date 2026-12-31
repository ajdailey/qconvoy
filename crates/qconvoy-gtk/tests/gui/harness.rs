//! What every display case shares: temp directories, the main-loop pump and
//! the waits on an effect, shortcut and widget lookups, the worker thread
//! list.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use gtk4::glib;
use gtk4::prelude::*;
use qconvoy_app::launch::{Mode, Settings};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A temp directory removed on drop.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(tag: &str) -> TempDir {
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir =
            std::env::temp_dir().join(format!("qconvoy-gtk-{tag}-{}-{n}", std::process::id()));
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

/// A [`HeldFetch`] for a startup's `fetch`.
pub fn held_fetch() -> Arc<HeldFetch> {
    Arc::default()
}

/// Runs the main loop until `done` holds or `bound` passes, also when tasks
/// arrive faster than they run; true when it held.
pub fn pump_until(bound: Duration, done: impl Fn() -> bool) -> bool {
    let ctx = glib::MainContext::default();
    let start = Instant::now();
    while start.elapsed() < bound {
        while start.elapsed() < bound && ctx.iteration(false) {}
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    done()
}

/// The bound of every wait on an effect: generous, since it costs nothing
/// when the case passes.
pub const WAIT: Duration = Duration::from_secs(30);

/// Runs the main loop until `check` passes; past [`WAIT`], fails with its
/// last error.
pub fn wait_for(check: impl Fn() -> Result<(), String>) {
    let last = RefCell::new(String::new());
    let passed = pump_until(WAIT, || check().map_err(|e| *last.borrow_mut() = e).is_ok());
    assert!(passed, "after {WAIT:?}: {}", last.borrow());
}

/// Runs the main loop until `done` holds; past [`WAIT`], fails naming
/// `what`.
pub fn wait_until(what: &str, done: impl Fn() -> bool) {
    wait_for(|| holds(done(), true, what));
}

/// `Ok` when `got` is `want`.
pub fn holds(got: bool, want: bool, what: &str) -> Result<(), String> {
    if got == want {
        Ok(())
    } else {
        Err(format!("{what} is {got}, not {want}"))
    }
}

/// Runs the main loop until a low-priority idle task queued now runs: every
/// idle task, posted message and redraw ready before it has run.
pub fn drain() {
    let ran = Rc::new(Cell::new(false));
    let set = Rc::clone(&ran);
    glib::idle_add_local_full(glib::Priority::LOW, move || {
        set.set(true);
        glib::ControlFlow::Break
    });
    wait_for(|| holds(ran.get(), true, "the marker task run"));
}

/// Drains, runs the main loop until `widget`'s window paints a frame, which
/// applies a queued style change and lays out a queued resize, then drains
/// what that frame queued.
pub fn settle(widget: &impl IsA<gtk4::Widget>) {
    drain();
    let clock = widget
        .frame_clock()
        .expect("a shown widget has a frame clock");
    let painted = Rc::new(Cell::new(false));
    let set = Rc::clone(&painted);
    let id = clock.connect_after_paint(move |_| set.set(true));
    clock.request_phase(gtk4::gdk::FrameClockPhase::AFTER_PAINT);
    wait_for(|| holds(painted.get(), true, "a painted frame"));
    clock.disconnect(id);
    drain();
}

/// Presents `window` and settles it: its first frame has painted and the
/// tasks that frame queued, the watchdog's start among them, have run.
pub fn show(window: &(impl IsA<gtk4::Window> + IsA<gtk4::Widget>)) {
    window.present();
    settle(window);
}

/// Waits until no shown top-level window's title starts with `title`.
pub fn closed(title: &str) {
    wait_for(|| holds(toplevel(title).is_some(), false, &format!("{title} open")));
}

pub fn tooltip(w: &impl IsA<gtk4::Widget>) -> String {
    w.as_ref()
        .tooltip_text()
        .map(|t| t.to_string())
        .unwrap_or_default()
}

pub fn shortcuts(widget: &gtk4::Widget) -> Vec<gtk4::Shortcut> {
    let mut out = Vec::new();
    let controllers = widget.observe_controllers();
    for i in 0..controllers.n_items() {
        if let Some(sc) = controllers
            .item(i)
            .and_downcast::<gtk4::ShortcutController>()
        {
            for j in 0..sc.n_items() {
                if let Some(s) = sc.item(j).and_downcast::<gtk4::Shortcut>() {
                    out.push(s);
                }
            }
        }
    }
    out
}

pub fn trigger_text(s: &gtk4::Shortcut) -> String {
    s.trigger()
        .map(|t| t.to_str().to_string())
        .unwrap_or_default()
}

/// Runs the shortcut bound to `key` on `widget`.
pub fn press(widget: &impl IsA<gtk4::Widget>, key: &str) {
    let w: &gtk4::Widget = widget.upcast_ref();
    let action = shortcuts(w)
        .into_iter()
        .find(|s| trigger_text(s) == key)
        .and_then(|s| s.action())
        .unwrap_or_else(|| panic!("no {key} shortcut"));
    action.activate(gtk4::ShortcutActionFlags::empty(), w, None);
}

/// The first image of `size` pixels under `w`; window decorations hold other
/// images, ordered differently across GTK versions.
pub fn find_image(w: &gtk4::Widget, size: i32) -> Option<gtk4::Image> {
    if let Some(i) = w.downcast_ref::<gtk4::Image>()
        && i.pixel_size() == size
    {
        return Some(i.clone());
    }
    let mut child = w.first_child();
    while let Some(c) = child {
        if let Some(i) = find_image(&c, size) {
            return Some(i);
        }
        child = c.next_sibling();
    }
    None
}

/// The first label under `w` showing `text`.
pub fn find_label(w: &gtk4::Widget, text: &str) -> Option<gtk4::Label> {
    if let Some(l) = w.downcast_ref::<gtk4::Label>()
        && l.text() == text
    {
        return Some(l.clone());
    }
    let mut child = w.first_child();
    while let Some(c) = child {
        if let Some(l) = find_label(&c, text) {
            return Some(l);
        }
        child = c.next_sibling();
    }
    None
}

/// The first search entry under `w`.
/// `w` and every widget under it, depth first.
pub fn descendants(w: &gtk4::Widget, out: &mut Vec<gtk4::Widget>) {
    out.push(w.clone());
    let mut child = w.first_child();
    while let Some(c) = child {
        descendants(&c, out);
        child = c.next_sibling();
    }
}

pub fn find_search_entry(w: &gtk4::Widget) -> Option<gtk4::SearchEntry> {
    if let Some(e) = w.downcast_ref::<gtk4::SearchEntry>() {
        return Some(e.clone());
    }
    let mut child = w.first_child();
    while let Some(c) = child {
        if let Some(e) = find_search_entry(&c) {
            return Some(e);
        }
        child = c.next_sibling();
    }
    None
}

/// The entries the first list view under `w` shows; a search field filters
/// them after its search delay.
pub fn list_rows(w: &gtk4::Widget) -> u32 {
    let mut all = Vec::new();
    descendants(w, &mut all);
    all.iter()
        .find_map(|l| l.downcast_ref::<gtk4::ListView>()?.model())
        .map_or(0, |m| m.n_items())
}

/// The open top-level window whose title starts with `title`.
pub fn toplevel(title: &str) -> Option<gtk4::Window> {
    gtk4::Window::list_toplevels()
        .into_iter()
        .filter_map(|w| w.downcast::<gtk4::Window>().ok())
        .find(|w| w.is_visible() && w.title().is_some_and(|t| t.starts_with(title)))
}

/// The first widget under `w`, `w` included, that `pick` accepts.
fn descendant(w: &gtk4::Widget, pick: &dyn Fn(&gtk4::Widget) -> bool) -> Option<gtk4::Widget> {
    if pick(w) {
        return Some(w.clone());
    }
    let mut child = w.first_child();
    while let Some(c) = child {
        if let Some(found) = descendant(&c, pick) {
            return Some(found);
        }
        child = c.next_sibling();
    }
    None
}

/// Focuses `field`, moves the focus to the first menu bar item and opens
/// its menu as F10 does, runs the window action `action` and closes the
/// menu as a chosen item does, and reports whether the focus is back in
/// `field` once the main loop has run.
pub fn menu_item_returns_the_focus(
    window: &gtk4::ApplicationWindow,
    field: &impl IsA<gtk4::Widget>,
    action: &str,
) -> bool {
    let field = field.upcast_ref::<gtk4::Widget>();
    let in_field =
        || GtkWindowExt::focus(window).is_some_and(|f| f == *field || f.is_ancestor(field));
    assert!(field.grab_focus());
    wait_until("the focus in the field", in_field);
    let bar = descendant(window.upcast_ref(), &|w| w.is::<gtk4::PopoverMenuBar>()).unwrap();
    let item = descendant(&bar, &|w| {
        w.is_focusable() && w.parent().is_some_and(|p| p != bar)
    })
    .unwrap_or(bar.first_child().unwrap());
    assert!(item.grab_focus(), "a menu bar item takes the focus");
    let menu = descendant(&bar, &|w| w.is::<gtk4::Popover>())
        .and_downcast::<gtk4::Popover>()
        .expect("the bar's menus exist when the bar is built");
    menu.popup();
    wait_until("the focus out of the field", || !in_field());
    WidgetExt::activate_action(window, action, None).unwrap();
    menu.popdown();
    pump_until(WAIT, in_field)
}

/// The UI task bound, asserted in a release build only: a debug build
/// opened the palette at the cap in 51 to 85 ms at load average 3 to 8
/// (measured), too close to the bound to assert, and host load from other
/// processes stretches any turn.
pub const TASK_BOUND: Duration = Duration::from_millis(100);

/// Waits until none of QConvoy's worker threads runs.
pub fn no_workers() {
    wait_for(|| {
        let left = worker_thread_names();
        holds(left.is_empty(), true, &format!("no worker in {left:?}"))
    });
}

/// QConvoy's worker threads now running in this process.
pub fn worker_thread_names() -> Vec<String> {
    let ours = [
        "watchdog",
        "save-prefs",
        "save-profiles",
        "remove-text",
        "add-paths",
        "read-key",
        "log-file",
        "recv-start",
        "recv-stop",
        "accept",
        "landing",
    ];
    let mut found = Vec::new();
    if let Ok(tasks) = std::fs::read_dir("/proc/self/task") {
        for t in tasks.flatten() {
            if let Ok(name) = std::fs::read_to_string(t.path().join("comm")) {
                let name = name.trim().to_string();
                if ours.contains(&name.as_str()) {
                    found.push(name);
                }
            }
        }
    }
    found
}

/// Runs the main loop for `d` and returns its longest single turn.
pub fn slowest_turn(d: Duration) -> Duration {
    let ctx = glib::MainContext::default();
    let start = Instant::now();
    let mut slowest = Duration::ZERO;
    while start.elapsed() < d {
        loop {
            let t = Instant::now();
            let more = ctx.iteration(false);
            slowest = slowest.max(t.elapsed());
            if !more {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    slowest
}
