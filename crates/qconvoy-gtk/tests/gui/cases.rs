use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gtk4::prelude::*;
use gtk4::{gdk, gio, glib};
use qconvoy_app::enablement::Reason;
use qconvoy_app::fields::SendFields;
use qconvoy_app::keymap::{self, KeyForm, Program};
use qconvoy_app::labels::{self, Control};
use qconvoy_app::launch::{Mode, Settings};
use qconvoy_app::send::SendControl;
use qconvoy_gtk::lifecycle::{self, Stop};
use qconvoy_gtk::menus;
use qconvoy_gtk::send::{self, App};

static NEXT: AtomicU64 = AtomicU64::new(0);

thread_local! {
    // One registered application for every case: registering a second one
    // with the same id fails.
    static APP: gtk4::Application = {
        let app = gtk4::Application::builder()
            .application_id("io.github.ajdailey.qconvoy.SendTest")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gio::Cancellable::NONE).unwrap();
        app
    };
}

/// A temp directory removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> TempDir {
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir =
            std::env::temp_dir().join(format!("qconvoy-gtk-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs the main loop until `done` holds or `bound` passes; true when it
/// held.
fn pump_until(bound: Duration, done: impl Fn() -> bool) -> bool {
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

fn pump(d: Duration) {
    pump_until(d, || false);
}

struct Fixture {
    _dir: TempDir,
    gtk_app: gtk4::Application,
    app: Rc<App>,
}

fn fixture(tag: &str) -> Fixture {
    let dir = TempDir::new(tag);
    let settings = Settings {
        mode: Mode::Explicit,
        dir: dir.path().join("settings"),
        install_dir: dir.path().join("install"),
    };
    let startup = qconvoy_app::load::<SendFields>(Program::Send, settings);
    let gtk_app = APP.with(Clone::clone);
    let app = send::build(&gtk_app, startup);
    app.w.window.present();
    pump(Duration::from_millis(100));
    Fixture {
        _dir: dir,
        gtk_app,
        app,
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.app.quit();
        self.app.w.window.destroy();
        pump(Duration::from_millis(20));
    }
}

fn tooltip(w: &impl IsA<gtk4::Widget>) -> String {
    w.as_ref()
        .tooltip_text()
        .map(|t| t.to_string())
        .unwrap_or_default()
}

fn enablement_renders_from_the_controller() {
    let f = fixture("enable");
    let w = &f.app.w;
    assert!(!w.send.is_sensitive());
    let want = labels::tooltip(
        Program::Send,
        Control::Send(SendControl::Send),
        KeyForm::Gtk,
        Err(Reason::NoHost),
    );
    assert_eq!(tooltip(&w.send), want);
    w.host.set_text("receiver.invalid");
    pump(Duration::from_millis(20));
    let want = labels::tooltip(
        Program::Send,
        Control::Send(SendControl::Send),
        KeyForm::Gtk,
        Err(Reason::NoKey),
    );
    assert_eq!(tooltip(&w.send), want);
    // An enabled control's tooltip carries its keys in GTK's form.
    assert!(w.add_files.is_sensitive());
    assert_eq!(tooltip(&w.add_files), "Add files to send (Ctrl+O)");
    assert!(!w.cancel.is_sensitive());
    // The menu action follows the same state.
    let send = w.window.lookup_action("send").unwrap();
    assert!(!send.is_enabled());
}

fn menus_and_accelerators_cover_the_keymap() {
    let f = fixture("menus");
    for c in keymap::commands(Program::Send) {
        let name = menus::action_name(c.id);
        let base = name.split("::").next().unwrap();
        assert!(f.app.w.window.lookup_action(base).is_some(), "{name}");
        if let (true, Some(keys)) = (menus::is_accelerator(&c), c.keys) {
            let accels = f.gtk_app.accels_for_action(&format!("win.{name}"));
            assert!(
                accels.iter().any(|a| a.as_str() == menus::accel(keys)),
                "{name}: {accels:?}"
            );
        }
    }
    for c in keymap::commands(Program::Send) {
        if let Some(keys) = c.keys {
            let text = menus::accel(keys);
            assert!(gtk4::accelerator_parse(&text).is_some(), "{text}");
        }
    }
    // Table keys and clipboard keys are not window accelerators.
    for id in [
        "win.remove-selected",
        "win.delete-rows",
        "win.copy",
        "win.paste",
    ] {
        assert!(f.gtk_app.accels_for_action(id).is_empty(), "{id}");
    }
}

fn theme_switches_at_run_time_and_reinks_icons() {
    let f = fixture("theme");
    let settings = gtk4::Settings::default().unwrap();
    WidgetExt::activate_action(&f.app.w.window, "win.theme", Some(&"dark".to_variant())).unwrap();
    pump(Duration::from_millis(20));
    assert!(settings.is_gtk_application_prefer_dark_theme());
    assert!(f.app.w.icons.dark());
    WidgetExt::activate_action(&f.app.w.window, "win.theme", Some(&"light".to_variant())).unwrap();
    pump(Duration::from_millis(20));
    assert!(!settings.is_gtk_application_prefer_dark_theme());
    assert!(!f.app.w.icons.dark());
    let state = f
        .app
        .w
        .window
        .lookup_action("theme")
        .unwrap()
        .state()
        .unwrap();
    assert_eq!(state.str(), Some("light"));
}

fn busy_cursor_follows_the_busy_count_and_rows_render() {
    let f = fixture("busy");
    let file = f._dir.path().join("a.txt");
    std::fs::write(&file, b"hello").unwrap();
    let cursor = |app: &App| {
        app.w
            .window
            .cursor()
            .and_then(|c| c.name())
            .map(|n| n.to_string())
    };
    // A key read from a FIFO blocks until a writer comes: busy meanwhile.
    let fifo = f._dir.path().join("key.fifo");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    f.app
        .shell
        .with("test-key", |c| c.set_key_file(Some(fifo.clone())));
    assert_eq!(cursor(&f.app).as_deref(), Some("progress"));
    assert!(!f.app.w.test.is_sensitive());
    assert!(
        f.app.w.cancel.is_sensitive(),
        "Cancel stays enabled while busy"
    );
    std::fs::write(&fifo, b"not a key\n").unwrap();
    assert!(pump_until(Duration::from_secs(5), || cursor(&f.app).is_none()));
    f.app
        .shell
        .with("test-add", |c| c.add_paths(vec![file], None));
    assert!(pump_until(Duration::from_secs(5), || f
        .app
        .w
        .store
        .n_items()
        == 1));
    assert!(pump_until(Duration::from_secs(5), || cursor(&f.app).is_none()));
    assert_eq!(f.app.w.status.text(), "Added 1 files");
    // Selecting the row in the view reaches the controller: Details fills.
    f.app.w.selection.select_item(0, true);
    pump(Duration::from_millis(20));
    assert!(
        f.app.w.details.text().starts_with("a.txt"),
        "{}",
        f.app.w.details.text()
    );
    assert!(f.app.w.remove.is_sensitive());
}

fn shortcuts(widget: &gtk4::Widget) -> Vec<gtk4::Shortcut> {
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

fn trigger_text(s: &gtk4::Shortcut) -> String {
    s.trigger()
        .map(|t| t.to_str().to_string())
        .unwrap_or_default()
}

fn context_keys_are_bound_and_open_the_menu() {
    let f = fixture("context");
    let table: gtk4::Widget = f.app.w.table.clone().upcast();
    let bound = shortcuts(&table);
    for key in ["<Shift>F10", "Menu", "Delete", "<Shift>Delete", "<Alt>Up"] {
        assert!(
            bound.iter().any(|s| trigger_text(s) == key),
            "table lacks {key}"
        );
    }
    let menu = bound
        .iter()
        .find(|s| trigger_text(s) == "Menu")
        .and_then(|s| s.action())
        .unwrap();
    assert!(!f.app.w.context.is_visible());
    menu.activate(gtk4::ShortcutActionFlags::empty(), &table, None);
    assert!(pump_until(Duration::from_secs(2), || f
        .app
        .w
        .context
        .is_visible()));
    f.app.w.context.popdown();
    for field in [
        f.app.w.host.clone().upcast::<gtk4::Widget>(),
        f.app.w.text.clone().upcast(),
    ] {
        let keys = shortcuts(&field);
        for key in ["<Shift>F10", "Menu"] {
            assert!(
                keys.iter().any(|s| trigger_text(s) == key),
                "field lacks {key}"
            );
        }
    }
}

/// The first image of `size` pixels under `w`; window decorations hold other
/// images, ordered differently across GTK versions.
fn find_image(w: &gtk4::Widget, size: i32) -> Option<gtk4::Image> {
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

fn about_opens_with_the_program_icon() {
    let f = fixture("about");
    assert_eq!(f.app.w.window.icon_name().as_deref(), Some("qconvoy"));
    WidgetExt::activate_action(&f.app.w.window, "win.about", None).unwrap();
    let about = || {
        gtk4::Window::list_toplevels()
            .into_iter()
            .filter_map(|w| w.downcast::<gtk4::Window>().ok())
            .find(|w| w.title().is_some_and(|t| t.starts_with("QConvoy Send ")))
    };
    assert!(pump_until(Duration::from_secs(2), || about().is_some()));
    let w = about().unwrap();
    assert!(w.is_modal());
    assert_eq!(w.icon_name().as_deref(), Some("qconvoy"));
    let image = find_image(w.upcast_ref(), 48).unwrap();
    // GTK 4.14 stores the SVG resource as a paintable, 4.18 as an icon.
    assert_ne!(image.storage_type(), gtk4::ImageType::Empty);
    w.close();
}

fn probe_warnings() -> usize {
    qconvoy_app::logs::get()
        .map(|l| l.lines())
        .unwrap_or_default()
        .iter()
        .filter(|l| l.contains("WARN") && l.contains("UI loop has not run a probe"))
        .count()
}

fn the_watchdog_starts_after_the_first_frame() {
    let before = probe_warnings();
    let f = fixture("watchdog");
    assert!(pump_until(Duration::from_secs(2), || worker_thread_names()
        .contains(&"watchdog".to_string())));
    pump(Duration::from_millis(600));
    assert_eq!(probe_warnings(), before, "a normal start logged a stall");
    // A block of the main loop after start still warns.
    glib::idle_add_local_once(|| std::thread::sleep(Duration::from_millis(300)));
    assert!(pump_until(Duration::from_secs(3), || probe_warnings() > before));
    drop(f);
}

fn worker_thread_names() -> Vec<String> {
    let ours = [
        "watchdog",
        "save-prefs",
        "save-profiles",
        "remove-text",
        "add-paths",
        "read-key",
        "log-file",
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

fn the_ordered_quit_leaves_no_worker() {
    let f = fixture("quit");
    assert!(pump_until(Duration::from_secs(2), || worker_thread_names()
        .contains(&"watchdog".to_string())));
    f.app.quit();
    assert!(f.app.quitting());
    assert_eq!(f.app.shell.stop(), Stop::Clean);
    assert!(!f.app.w.window.is_visible());
    assert!(
        pump_until(Duration::from_secs(2), || worker_thread_names().is_empty()),
        "{:?}",
        worker_thread_names()
    );
    // A second quit does nothing.
    f.app.quit();
    assert_eq!(
        lifecycle::exit_code(
            glib::ExitCode::SUCCESS,
            Stop::Running,
            Some(f.app.shell.stop())
        ),
        0
    );
}

fn sigterm_closes_the_window_through_the_ordered_quit() {
    let f = fixture("sigterm");
    lifecycle::watch_signals(&f.app.w.window);
    let status = std::process::Command::new("kill")
        .args(["-TERM", &std::process::id().to_string()])
        .status()
        .unwrap();
    assert!(status.success());
    assert!(pump_until(Duration::from_secs(5), || f.app.quitting()));
    assert_eq!(f.app.shell.stop(), Stop::Clean);
}

pub fn main() -> ExitCode {
    let display = std::env::var_os("DISPLAY").filter(|v| !v.is_empty());
    let wayland = std::env::var_os("WAYLAND_DISPLAY").filter(|v| !v.is_empty());
    if display.is_none() && wayland.is_none() {
        println!("gui: skipped, no display (run under xvfb-run -a)");
        return ExitCode::SUCCESS;
    }
    if display.is_some() {
        gdk::set_allowed_backends("x11");
    }
    // The logger's ring holds the watchdog's lines for the watchdog case;
    // it writes no file unless Debug Log File is on.
    let logs = TempDir::new("logs");
    if let Err(e) = qconvoy_app::logs::install(Program::Send, logs.path()) {
        println!("gui: logger not installed: {e}");
    }
    if let Err(e) = gtk4::init() {
        println!("gui: skipped, GTK did not start: {e}");
        return ExitCode::SUCCESS;
    }
    let cases: [(&str, fn()); 9] = [
        // First: only the process's first window pays the one-time cost.
        (
            "the_watchdog_starts_after_the_first_frame",
            the_watchdog_starts_after_the_first_frame,
        ),
        (
            "enablement_renders_from_the_controller",
            enablement_renders_from_the_controller,
        ),
        (
            "menus_and_accelerators_cover_the_keymap",
            menus_and_accelerators_cover_the_keymap,
        ),
        (
            "theme_switches_at_run_time_and_reinks_icons",
            theme_switches_at_run_time_and_reinks_icons,
        ),
        (
            "busy_cursor_follows_the_busy_count_and_rows_render",
            busy_cursor_follows_the_busy_count_and_rows_render,
        ),
        (
            "context_keys_are_bound_and_open_the_menu",
            context_keys_are_bound_and_open_the_menu,
        ),
        (
            "about_opens_with_the_program_icon",
            about_opens_with_the_program_icon,
        ),
        (
            "the_ordered_quit_leaves_no_worker",
            the_ordered_quit_leaves_no_worker,
        ),
        (
            "sigterm_closes_the_window_through_the_ordered_quit",
            sigterm_closes_the_window_through_the_ordered_quit,
        ),
    ];
    let mut failed = 0;
    for (name, case) in cases {
        match catch_unwind(AssertUnwindSafe(case)) {
            Ok(()) => println!("test {name} ... ok"),
            Err(_) => {
                println!("test {name} ... FAILED");
                failed += 1;
            }
        }
    }
    println!(
        "test result: {}. {} passed; {failed} failed",
        if failed == 0 { "ok" } else { "FAILED" },
        cases.len() - failed
    );
    if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
