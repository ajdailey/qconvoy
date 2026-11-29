//! What every display case shares: temp directories, the main-loop pump,
//! shortcut and widget lookups, the worker thread list.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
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

/// Runs the main loop until `done` holds or `bound` passes; true when it
/// held.
pub fn pump_until(bound: Duration, done: impl Fn() -> bool) -> bool {
    let ctx = glib::MainContext::default();
    let start = Instant::now();
    while start.elapsed() < bound {
        while ctx.iteration(false) {}
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    done()
}

pub fn pump(d: Duration) {
    pump_until(d, || false);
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

/// The open top-level window whose title starts with `title`.
pub fn toplevel(title: &str) -> Option<gtk4::Window> {
    gtk4::Window::list_toplevels()
        .into_iter()
        .filter_map(|w| w.downcast::<gtk4::Window>().ok())
        .find(|w| w.is_visible() && w.title().is_some_and(|t| t.starts_with(title)))
}

pub fn probe_warnings() -> usize {
    qconvoy_app::logs::get()
        .map(|l| l.lines())
        .unwrap_or_default()
        .iter()
        .filter(|l| l.contains("WARN") && l.contains("UI loop has not run a probe"))
        .count()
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
