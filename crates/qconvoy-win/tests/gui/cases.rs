//! The Win32 cases of `qconvoy-receive` and the shared plumbing; `main`
//! runs them, then the window cases and the `qconvoy-send` cases.

use std::process::ExitCode;
use std::time::{Duration, Instant};

use qconvoy_app::catalog;
use qconvoy_app::enablement::Reason;
use qconvoy_app::keymap::{self, CommandId, Item, KeyForm, Program, Scope};
use qconvoy_app::labels::{self, Control};
use qconvoy_app::logs;
use qconvoy_app::prefs::Theme;
use qconvoy_app::receive::{MAX_LOG, ReceiveControl};
use qconvoy_app::watchdog::record::{self, Kind, Mark};
use qconvoy_win::frame::{CommandHandler, handler};
use qconvoy_win::menus::{self, Commands};
use qconvoy_win::shell::Stop;
use qconvoy_win::sys::menu::{ItemState, Menu};
use qconvoy_win::sys::{Hwnd, process, svg, theme};
use qconvoy_win::sys::{controls, droptarget};

use super::harness::*;

type Case = (&'static str, fn());

const CASES: [Case; 15] = [
    (
        "menus_and_accelerators_cover_the_keymap",
        menus_and_accelerators_cover_the_keymap,
    ),
    (
        "icons_render_on_menus_and_buttons",
        icons_render_on_menus_and_buttons,
    ),
    (
        "the_theme_chosen_at_start_applies",
        the_theme_chosen_at_start_applies,
    ),
    (
        "enablement_and_tooltips_render_from_the_controller",
        enablement_and_tooltips_render_from_the_controller,
    ),
    (
        "a_busy_worker_shows_the_busy_cursor",
        a_busy_worker_shows_the_busy_cursor,
    ),
    (
        "the_received_log_keeps_its_cap_and_its_menu",
        the_received_log_keeps_its_cap_and_its_menu,
    ),
    (
        "every_frame_command_opens_its_window",
        every_frame_command_opens_its_window,
    ),
    (
        "a_dialog_answer_reaches_the_controller",
        a_dialog_answer_reaches_the_controller,
    ),
    (
        "a_key_file_dropped_on_the_key_field_is_read",
        a_key_file_dropped_on_the_key_field_is_read,
    ),
    (
        "a_zoom_keeps_the_window_icons_and_the_task_bound",
        a_zoom_keeps_the_window_icons_and_the_task_bound,
    ),
    (
        "the_receiver_runs_and_the_ordered_quit_leaves_no_thread",
        the_receiver_runs_and_the_ordered_quit_leaves_no_thread,
    ),
    (
        "quit_from_the_menu_is_ordered_and_idempotent",
        quit_from_the_menu_is_ordered_and_idempotent,
    ),
    (
        "a_session_end_runs_the_ordered_quit",
        a_session_end_runs_the_ordered_quit,
    ),
    (
        "a_console_close_waits_for_the_ordered_quit",
        a_console_close_waits_for_the_ordered_quit,
    ),
    ("no_ui_task_passed_its_bound", no_ui_task_passed_its_bound),
];

pub fn main() -> ExitCode {
    let logs_dir = TempDir::new("logs");
    if let Err(e) = logs::install(Program::Receive, logs_dir.path()) {
        eprintln!("logger: {e}");
    }
    let filter: Option<String> = std::env::args().skip(1).find(|a| !a.starts_with('-'));
    let mut failed = 0;
    let all = super::about_cases::CASES
        .into_iter()
        .chain(CASES)
        .chain(super::allow_cases::CASES)
        .chain(super::window_cases::CASES)
        .chain(super::theme_cases::CASES)
        .chain(super::icon_cases::CASES)
        .chain(super::title_cases::CASES)
        .chain(super::layout_cases::CASES)
        .chain(super::render_cases::CASES)
        .chain(super::shot_cases::CASES)
        .chain(super::send_cases::CASES)
        .chain(super::cap_cases::CASES)
        .chain(super::focus_cases::CASES)
        .chain(super::edit_cases::CASES)
        .chain(super::indicator_cases::CASES)
        .chain(super::announce_cases::CASES)
        .chain(super::startup_cases::CASES);
    for (name, case) in all {
        if filter.as_deref().is_some_and(|f| !name.contains(f)) {
            continue;
        }
        let start = Instant::now();
        match std::panic::catch_unwind(case) {
            Ok(()) => println!("test {name} ... ok ({} ms)", start.elapsed().as_millis()),
            Err(_) => {
                println!("test {name} ... FAILED");
                failed += 1;
            }
        }
    }
    // Read by scripts/repeat-gui.sh; a slow line the ring evicted comes from
    // parts::slow.
    let recent = qconvoy_app::parts::recent();
    for line in &recent {
        println!("{line}");
    }
    for line in qconvoy_app::parts::slow() {
        if !recent.contains(&line) {
            println!("{line}");
        }
    }
    for line in record::since(&Mark::default(), Kind::Task) {
        println!("stall: {line}");
    }
    println!("{failed} failed");
    svg::release();
    if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Every item of a menu bar, submenus entered.
fn all_items(bar: &Menu) -> Vec<ItemState> {
    let mut out = Vec::new();
    for (pos, item) in (0u32..).zip(bar.items()) {
        if item.submenu
            && let Some(sub) = bar.sub(pos)
        {
            out.extend(all_items(&sub));
        } else {
            out.push(item);
        }
    }
    out
}

fn menus_and_accelerators_cover_the_keymap() {
    let f = fixture("menus");
    let frame = &f.app.frame;
    let commands = Commands::new(Program::Receive);
    let items = all_items(&Menu::of(frame.window).unwrap());
    for c in keymap::commands(Program::Receive) {
        let id = commands.menu_id(c.id).unwrap();
        let item = items
            .iter()
            .find(|i| i.id == id)
            .unwrap_or_else(|| panic!("{:?} has no menu item", c.id));
        assert_eq!(item.text, menus::item_text(&c), "{:?}", c.id);
        assert_eq!(commands.command(id), Some(c.id));
    }
    let keys = frame.accel().as_ref().unwrap().keys();
    for c in keymap::commands(Program::Receive) {
        let Some(k) = c.keys_for(KeyForm::Windows) else {
            continue;
        };
        let Some(vk) = menus::virtual_key(k.key) else {
            continue;
        };
        let bound = keys
            .iter()
            .any(|a| a.vk == vk && a.ctrl == k.primary && a.shift == k.shift && a.alt == k.alt);
        let want = c.scope == Scope::Window && !menus::is_clipboard(c.id);
        assert_eq!(bound, want, "{:?} accelerator", c.id);
        if c.scope == Scope::Table {
            assert_eq!(
                menus::table_command(&commands, vk, k.primary, k.shift, k.alt),
                Some(c.id)
            );
        }
    }
    // Every window-scope key with a virtual key is bound exactly once.
    let mut seen = keys
        .iter()
        .map(|a| (a.vk, a.ctrl, a.shift, a.alt))
        .collect::<Vec<_>>();
    seen.sort_unstable();
    let n = seen.len();
    seen.dedup();
    assert_eq!(seen.len(), n, "a key is bound twice");
    // Mnemonics are unique in each top menu.
    let bar = Menu::of(frame.window).unwrap();
    for pos in 0..4u32 {
        let sub = bar.sub(pos).unwrap();
        let mut marks: Vec<char> = sub
            .items()
            .iter()
            .filter_map(|i| keymap::mnemonic(i.text.split('\t').next().unwrap_or("")))
            .collect();
        let n = marks.len();
        marks.sort_unstable();
        marks.dedup();
        assert_eq!(marks.len(), n, "a mnemonic repeats in menu {pos}");
    }
}

fn icons_render_on_menus_and_buttons() {
    let f = fixture("icons");
    let items = all_items(&Menu::of(f.app.frame.window).unwrap());
    assert!(!items.is_empty());
    for item in items.iter().filter(|i| i.id != 0) {
        assert!(item.bitmap, "menu item {} has no icon", item.text);
    }
    let px = qconvoy_win::icons::pixels(qconvoy_win::icons::Icon::Add, false, 16).unwrap();
    assert_eq!(px.bgra.len(), 16 * 16 * 4);
    assert!(px.visible(), "the rendered icon has ink");
    let app = qconvoy_win::icons::app_pixels(Program::Receive, true, 48).unwrap();
    assert!(app.visible());
    // Check and radio items show the icon of their state.
    let check = keymap::commands(Program::Receive)
        .into_iter()
        .filter(|c| c.item != Item::Plain)
        .count();
    assert!(check >= 4);
}

fn the_theme_chosen_at_start_applies() {
    let dark = fixture_with("dark", Theme::Dark);
    assert!(theme::dark_title(dark.app.frame.window), "dark title bar");
    assert_eq!(dark.app.frame.theme(), Theme::Dark);
    drop(dark);
    let light = fixture_with("light", Theme::Light);
    assert!(
        !theme::dark_title(light.app.frame.window),
        "light title bar"
    );
    // The radio items show the theme in use.
    let items = all_items(&Menu::of(light.app.frame.window).unwrap());
    let commands = Commands::new(Program::Receive);
    let light_item = commands.menu_id(CommandId::ThemeLight).unwrap();
    assert!(items.iter().any(|i| i.id == light_item && i.checked));
    drop(light);
    let system = fixture_with("system", Theme::System);
    assert_eq!(
        theme::dark_title(system.app.frame.window),
        theme::apps_dark()
    );
}

fn enablement_and_tooltips_render_from_the_controller() {
    let f = fixture("enable");
    let w = &f.app.w;
    let frame = &f.app.frame;
    assert!(
        !w.receive.enabled(),
        "Receive needs an address, a folder and a key"
    );
    let tip = frame.tips.text(w.receive);
    assert!(
        [
            Reason::NoAddress,
            Reason::NoPort,
            Reason::NoLanding,
            Reason::NoKey
        ]
        .iter()
        .any(|r| tip == catalog::reason(*r)),
        "{tip}"
    );
    w.bind.set_text("127.0.0.1");
    w.port.set_text(&free_port().to_string());
    let landing = f.dir.path().join("in");
    std::fs::create_dir_all(&landing).unwrap();
    let key = key_file(f.dir.path());
    frame.shell.with("test-fields", |c| {
        c.set_landing(Some(landing.clone()));
        c.set_key_file(Some(key.clone()));
    });
    assert!(
        pump_until(Duration::from_secs(5), || w.receive.enabled()),
        "{}",
        frame.tips.text(w.receive)
    );
    assert_eq!(w.landing.text(), landing.to_string_lossy());
    assert!(
        !frame.fingerprint.text().is_empty(),
        "the key read shows its fingerprint"
    );
    let enabled_tip = frame.tips.text(w.receive);
    assert!(enabled_tip.ends_with("(Ctrl+R)"), "{enabled_tip}");
    // The staging field shows the default as its cue; reset needs a choice.
    assert!(!w.staging_reset.enabled());
    assert_eq!(w.staging.text(), "");
    // Every control has an accessible name from the catalog.
    for c in ReceiveControl::ALL {
        assert!(!labels::label(Control::Receive(c)).name.is_empty());
    }
    // Receive at Startup: the check box shows the controller's state.
    assert!(!controls::checked(w.at_startup));
    controls::click(w.at_startup);
    assert!(pump_until(Duration::from_secs(2), || controls::checked(
        w.at_startup
    )));
}

fn a_busy_worker_shows_the_busy_cursor() {
    let f = fixture("busy");
    let frame = &f.app.frame;
    assert!(!frame.busy_cursor());
    f.app.run_command(CommandId::CheckForUpdates);
    assert!(pump_until(Duration::from_secs(2), || frame.busy_cursor()));
    assert!(
        !f.app.w.browse_key.enabled(),
        "busy-gated controls are disabled"
    );
    assert_eq!(
        frame.tips.text(f.app.w.browse_key),
        catalog::reason(Reason::Busy)
    );
    f.fetch.release();
    assert!(pump_until(Duration::from_secs(5), || !frame.busy_cursor()));
    assert!(f.app.w.browse_key.enabled());
}

fn the_received_log_keeps_its_cap_and_its_menu() {
    let f = fixture("log");
    let frame = &f.app.frame;
    for n in 0..=MAX_LOG {
        frame.post(landed(f.dir.path(), n));
    }
    assert!(
        pump_until(Duration::from_secs(30), || f.app.rows.borrow().len()
            == MAX_LOG
            && frame.status.text() == format!("Received file-{MAX_LOG}.txt")),
        "{} rows, {}",
        f.app.rows.borrow().len(),
        frame.status.text()
    );
    let first = f
        .app
        .rows
        .borrow()
        .front()
        .map(|r| r.cells.clone())
        .unwrap();
    assert_eq!(first[1], "file-1.txt", "the oldest row left");
    assert_eq!(first[3], "127.0.0.1:40000");
    assert!(!first[0].is_empty(), "local time");
    // One selected row enables Show in Folder and Copy Path.
    assert!(!f.app.w.copy_path.enabled());
    controls::focus_row(f.app.w.table, 0);
    assert!(pump_until(Duration::from_secs(2), || f
        .app
        .w
        .copy_path
        .enabled()));
    // Select All on the full log, then Remove from Log.
    controls::select_all_rows(f.app.w.table);
    assert!(pump_until(Duration::from_secs(5), || f
        .app
        .selected
        .borrow()
        .len()
        == MAX_LOG));
    f.app.run_command(CommandId::RemoveFromLog);
    assert!(pump_until(Duration::from_secs(5), || f
        .app
        .rows
        .borrow()
        .is_empty()));
}

fn every_frame_command_opens_its_window() {
    let f = fixture("frame-commands");
    let frame = &f.app.frame;
    for c in keymap::commands(Program::Receive) {
        let _ = handler(c.id);
    }
    for id in [
        CommandId::CommandPalette,
        CommandId::KeyboardShortcuts,
        CommandId::ShowLog,
        CommandId::CommandLineOptions,
        CommandId::About,
        CommandId::ManageProfiles,
    ] {
        let before = frame.dialogs.borrow().iter().filter(|d| d.exists()).count();
        f.app.run_command(id);
        assert!(
            pump_until(Duration::from_secs(5), || frame
                .dialogs
                .borrow()
                .iter()
                .filter(|d| d.exists())
                .count()
                > before),
            "{id:?} opened no window"
        );
        let opened: Vec<Hwnd> = frame
            .dialogs
            .borrow()
            .iter()
            .copied()
            .filter(|d| d.exists())
            .collect();
        for d in opened {
            assert!(d.visible());
            assert!(!frame.window.enabled(), "{id:?} is modal");
            d.close();
        }
        pump(Duration::from_millis(20));
        assert!(frame.window.enabled(), "{id:?} left the window disabled");
    }
    assert_eq!(
        handler(CommandId::Cut),
        CommandHandler::Field(controls::EditOp::Cut)
    );
    f.app.run_command(CommandId::UserGuide);
    assert!(pump_until(Duration::from_secs(10), || frame
        .status
        .text()
        .starts_with("The user guide is not installed")));
}

fn a_dialog_answer_reaches_the_controller() {
    let f = fixture("answer");
    let frame = &f.app.frame;
    f.app.run_command(CommandId::SaveProfileAs);
    let open = || frame.dialogs.borrow().iter().copied().find(|d| d.exists());
    assert!(pump_until(Duration::from_secs(5), || open().is_some()));
    let dialog = open().unwrap();
    assert!(!frame.window.enabled(), "the name dialog is modal");
    let children = dialog.children();
    let field = children
        .iter()
        .copied()
        .find(|c| controls::is_edit(*c))
        .unwrap();
    let ok = children.iter().copied().find(|c| c.id() == 1).unwrap();
    field.set_text("Office");
    controls::click(ok);
    assert!(
        pump_until(Duration::from_secs(5), || frame.names.borrow().as_slice()
            == ["Office"]),
        "{:?}",
        frame.names.borrow()
    );
    assert!(!dialog.exists() && frame.window.enabled());
    assert_eq!(controls::selected_item(frame.profiles), Some(0));
}

fn the_receiver_runs_and_the_ordered_quit_leaves_no_thread() {
    let f = fixture("recv-quit");
    let w = &f.app.w;
    assert!(
        pump_until(Duration::from_secs(5), || worker_thread_names()
            .contains(&"watchdog".to_string())),
        "{:?}",
        worker_thread_names()
    );
    w.bind.set_text("127.0.0.1");
    w.port.set_text(&free_port().to_string());
    let landing = f.dir.path().join("in");
    std::fs::create_dir_all(&landing).unwrap();
    let key = key_file(f.dir.path());
    f.app.frame.shell.with("test-fields", |c| {
        c.set_landing(Some(landing.clone()));
        c.set_key_file(Some(key.clone()));
    });
    assert!(pump_until(Duration::from_secs(5), || w.receive.enabled()));
    controls::click(w.receive);
    assert!(
        pump_until(Duration::from_secs(5), || w.stop.enabled()
            && f.app
                .frame
                .status
                .text()
                .starts_with("Receiving on 127.0.0.1:")),
        "{}",
        f.app.frame.status.text()
    );
    assert!(!w.bind.enabled(), "fields are disabled while receiving");
    f.app.frame.window.close();
    assert_eq!(f.app.frame.shell.stop(), Stop::Clean);
    assert!(!f.app.frame.window.exists());
    assert!(
        pump_until(Duration::from_secs(5), || worker_thread_names().is_empty()),
        "{:?}",
        worker_thread_names()
    );
}

/// The Receive key field takes a dropped key file through the controller,
/// as Send's does, and refuses one while the field is disabled.
fn a_key_file_dropped_on_the_key_field_is_read() {
    let f = fixture("receive-key-drop");
    let w = &f.app.w;
    assert!(droptarget::registered(w.key));
    let key = key_file(f.dir.path());
    let (kx, ky) = w.key.to_screen(4, 4);
    assert!(droptarget::simulate(
        w.key,
        std::slice::from_ref(&key),
        kx,
        ky
    ));
    assert!(pump_until(Duration::from_secs(5), || !f
        .app
        .frame
        .fingerprint
        .text()
        .is_empty()));
    assert_eq!(w.key.text(), key.to_string_lossy());
    // A held update check keeps a worker busy, which disables the field.
    f.app.run_command(CommandId::CheckForUpdates);
    assert!(pump_until(Duration::from_secs(5), || !w.key.enabled()));
    let other = f.dir.path().join("other.key");
    std::fs::copy(&key, &other).unwrap();
    assert!(
        !droptarget::simulate(w.key, std::slice::from_ref(&other), kx, ky),
        "a disabled key field refuses the drop"
    );
    assert_eq!(w.key.text(), key.to_string_lossy());
    f.fetch.release();
}

/// A zoom at the same DPI rebuilds the fonts only: the window keeps its
/// icon handles. Prints each zoom task's parts; the 100 ms bound is
/// asserted in a release build.
fn a_zoom_keeps_the_window_icons_and_the_task_bound() {
    let f = fixture("zoom-parts");
    let window = f.app.frame.window;
    let icons = qconvoy_win::sys::gdi::window_icons(window);
    assert_ne!(icons, (0, 0), "the window has its icons");
    let before = Mark::now();
    for id in [CommandId::ZoomIn, CommandId::ZoomIn, CommandId::ZoomReset] {
        let t = Instant::now();
        f.app.run_command(id);
        println!("  {id:?}: {} ms", t.elapsed().as_millis());
        pump(Duration::from_millis(20));
        assert_eq!(qconvoy_win::sys::gdi::window_icons(window), icons);
    }
    for line in qconvoy_app::parts::recent()
        .iter()
        .filter(|l| l.contains("Zoom"))
    {
        println!("  {line}");
    }
    let s = record::since(&before, Kind::Task);
    if !cfg!(debug_assertions) {
        assert!(s.is_empty(), "{s:#?}");
    }
}

fn quit_from_the_menu_is_ordered_and_idempotent() {
    let f = fixture("quit");
    let joins = || {
        qconvoy_app::parts::recent()
            .iter()
            .filter(|l| l.contains(", join "))
            .count()
    };
    let before = joins();
    assert!(droptarget::registered(f.app.w.key));
    f.app.run_command(CommandId::Quit);
    assert!(pump_until(Duration::from_secs(5), || !f
        .app
        .frame
        .window
        .exists()));
    assert!(f.app.frame.quitting());
    assert!(
        !droptarget::registered(f.app.w.key),
        "the key field's drop target is revoked"
    );
    assert_eq!(joins(), before, "the worker join ran inside a timed task");
    f.app.quit();
    assert_eq!(f.app.frame.shell.stop(), Stop::Clean);
    assert!(
        pump_until(Duration::from_secs(5), || worker_thread_names().is_empty()),
        "{:?}",
        worker_thread_names()
    );
}

fn a_session_end_runs_the_ordered_quit() {
    let f = fixture("end-session");
    let hwnd = f.app.frame.window;
    qconvoy_win::sys::window::send_end_session(hwnd);
    assert!(
        f.app.frame.quitting(),
        "WM_ENDSESSION ran the quit before returning"
    );
    assert_eq!(f.app.frame.shell.stop(), Stop::Clean);
    assert!(pump_until(Duration::from_secs(5), || worker_thread_names().is_empty()));
}

fn a_console_close_waits_for_the_ordered_quit() {
    let f = fixture("console");
    process::watch_console(f.app.frame.window);
    #[allow(
        clippy::disallowed_methods,
        reason = "the console handler's own thread"
    )]
    let handler = std::thread::spawn(|| process::simulate_console_close(Duration::from_secs(10)));
    assert!(pump_until(Duration::from_secs(5), || !f
        .app
        .frame
        .window
        .exists()));
    assert!(
        !handler.is_finished(),
        "the handler waits for the quit to finish"
    );
    process::stop_finished();
    assert!(handler.join().unwrap(), "the handler was released");
    assert_eq!(f.app.frame.shell.stop(), Stop::Clean);
}

fn no_ui_task_passed_its_bound() {
    let s = record::since(&Mark::default(), Kind::Task);
    assert!(s.is_empty(), "{s:#?}");
}
