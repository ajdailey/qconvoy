//! Display cases of `qconvoy-receive`, and the command-handler case of both
//! programs.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gtk4::prelude::*;
use gtk4::{gio, glib};
use qconvoy_app::catalog;
use qconvoy_app::enablement::Reason;
use qconvoy_app::fields::ReceiveFields;
use qconvoy_app::keymap::{self, CommandId, KeyForm, Program};
use qconvoy_app::labels::{self, Control};
use qconvoy_app::receive::{MAX_LOG, ReceiveControl, ReceiveMsg};
use qconvoy_core::receiver::Received;
use qconvoy_core::records::LandedEntry;
use qconvoy_gtk::frame::{Handler, handler};
use qconvoy_gtk::lifecycle::Stop;
use qconvoy_gtk::receive::{self, App};
use qconvoy_proto::id::MessageId;
use qconvoy_proto::key::Psk;

use super::harness::*;

thread_local! {
    static APP: gtk4::Application = {
        let app = gtk4::Application::builder()
            .application_id("io.github.ajdailey.qconvoy.ReceiveTest")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gio::Cancellable::NONE).unwrap();
        app
    };
}

pub struct Fixture {
    pub dir: TempDir,
    pub app: Rc<App>,
}

pub fn fixture(tag: &str) -> Fixture {
    fixture_with(tag, |_| {})
}

/// A shown Receive window over settings `edit` changes first.
fn fixture_with(tag: &str, edit: impl FnOnce(&mut qconvoy_app::Startup<ReceiveFields>)) -> Fixture {
    let dir = TempDir::new(tag);
    let mut startup = qconvoy_app::load::<ReceiveFields>(Program::Receive, dir.settings());
    edit(&mut startup);
    let app = receive::build(&APP.with(Clone::clone), startup);
    app.frame.window.present();
    pump(Duration::from_millis(100));
    Fixture { dir, app }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.app.quit();
        self.app.frame.window.destroy();
        pump(Duration::from_millis(20));
    }
}

/// A key file with a fixed test key.
pub fn key_file(dir: &Path) -> PathBuf {
    let path = dir.join("test.key");
    qconvoy_core::keyfile::write_key_file(&path, &Psk::from_bytes([0x5a; 32])).unwrap();
    path
}

fn reason_tip(control: ReceiveControl, reason: Reason) -> String {
    labels::tooltip(
        Program::Receive,
        Control::Receive(control),
        KeyForm::Gtk,
        Err(reason),
    )
}

fn landed(dir: &Path, n: usize) -> ReceiveMsg {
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

pub fn receive_fields_and_enablement_render_from_the_controller() {
    let f = fixture("recv-enable");
    let w = &f.app.w;
    assert_eq!(
        f.app.frame.window.icon_name().as_deref(),
        Some("qconvoy-receive")
    );
    assert_eq!(w.bind.text(), "0.0.0.0");
    assert_eq!(w.port.text(), "7655");
    assert!(!w.receive.is_sensitive());
    assert_eq!(
        tooltip(&w.receive),
        reason_tip(ReceiveControl::Receive, Reason::NoLanding)
    );
    assert!(!w.stop.is_sensitive());
    // The staging field shows the default beside the landing folder.
    let landing = f.dir.path().join("in");
    f.app
        .frame
        .shell
        .with("test-landing", |c| c.set_landing(Some(landing.clone())));
    let want = catalog::staging_default(&landing.with_extension("staging").to_string_lossy());
    assert_eq!(w.staging.placeholder_text().as_deref(), Some(want.as_str()));
    assert_eq!(
        tooltip(&w.receive),
        reason_tip(ReceiveControl::Receive, Reason::NoKey)
    );
    let staging = f.dir.path().join("stage");
    f.app
        .frame
        .shell
        .with("test-staging", |c| c.set_staging(Some(staging.clone())));
    assert_eq!(w.staging.text().as_str(), staging.to_string_lossy());
    // The keys run in the capture phase: the field's text child takes
    // Delete and Backspace for itself in the bubble phase.
    let controllers = w.staging.observe_controllers();
    let phase = (0..controllers.n_items())
        .filter_map(|i| {
            controllers
                .item(i)
                .and_downcast::<gtk4::ShortcutController>()
        })
        .find(|c| {
            (0..c.n_items())
                .filter_map(|j| c.item(j).and_downcast::<gtk4::Shortcut>())
                .any(|s| trigger_text(&s) == "BackSpace")
        })
        .map(|c| c.propagation_phase());
    assert_eq!(phase, Some(gtk4::PropagationPhase::Capture));
    press(&w.staging, "BackSpace");
    assert_eq!(w.staging.text(), "", "Backspace returns to the default");
    // A key file read on a worker fills the fingerprint and enables Receive.
    let key = key_file(f.dir.path());
    f.app
        .frame
        .shell
        .with("test-key", |c| c.set_key_file(Some(key.clone())));
    assert!(pump_until(Duration::from_secs(5), || w
        .receive
        .is_sensitive()));
    assert!(!f.app.frame.fingerprint.text().is_empty());
    assert_eq!(tooltip(&w.receive), "Start receiving (Ctrl+R)");
    // Receive at Startup: the check box and the menu item share the state.
    assert!(!w.at_startup.is_active());
    w.at_startup.emit_by_name::<()>("activate", &[]);
    pump(Duration::from_millis(20));
    let state = f
        .app
        .frame
        .window
        .lookup_action("receive-at-startup")
        .unwrap()
        .state()
        .and_then(|v| v.get::<bool>());
    assert_eq!((w.at_startup.is_active(), state), (true, Some(true)));
}

pub fn a_busy_worker_shows_busy_with_receive_disabled() {
    let held = held_fetch();
    let fetch = held.clone();
    let f = fixture_with("recv-busy", |s| s.fetch = fetch);
    let cursor = || {
        f.app
            .frame
            .window
            .cursor()
            .and_then(|c| c.name())
            .map(|n| n.to_string())
    };
    // A manual update check holds a busy worker until the fetch is released.
    WidgetExt::activate_action(&f.app.frame.window, "win.check-for-updates", None).unwrap();
    pump(Duration::from_millis(20));
    assert_eq!(cursor().as_deref(), Some("progress"));
    assert_eq!(
        tooltip(&f.app.w.generate_key),
        reason_tip(ReceiveControl::GenerateKey, Reason::Busy)
    );
    held.release();
    assert!(pump_until(Duration::from_secs(5), || cursor().is_none()));
    assert!(f.app.w.generate_key.is_sensitive());
    // The failed check opens the update dialog.
    for w in gtk4::Window::list_toplevels() {
        if let Ok(w) = w.downcast::<gtk4::Window>()
            && w != *f.app.frame.window.upcast_ref::<gtk4::Window>()
        {
            w.destroy();
        }
    }
}

/// The Receive key field takes a dropped key file through the controller,
/// as Send's does, and refuses one while the field is insensitive.
pub fn a_key_file_dropped_on_the_key_field_is_read() {
    let held = held_fetch();
    let fetch = held.clone();
    let f = fixture_with("recv-key-drop", |s| s.fetch = fetch);
    let (frame, w) = (&f.app.frame, &f.app.w);
    let controllers = w.key.observe_controllers();
    assert!(
        (0..controllers.n_items()).any(|i| controllers
            .item(i)
            .and_downcast::<gtk4::DropTarget>()
            .is_some()),
        "the key field has a drop target"
    );
    let key = key_file(f.dir.path());
    let list = gtk4::gdk::FileList::from_array(&[gio::File::for_path(&key)]);
    assert!(qconvoy_gtk::keydrop::dropped(frame, &w.key, &list));
    assert!(pump_until(Duration::from_secs(5), || !frame
        .fingerprint
        .text()
        .is_empty()));
    assert_eq!(w.key.text().as_str(), key.to_string_lossy());
    // A held update check keeps a worker busy, which makes the field
    // insensitive.
    WidgetExt::activate_action(&frame.window, "win.check-for-updates", None).unwrap();
    assert!(pump_until(Duration::from_secs(5), || !w.key.is_sensitive()));
    let other = f.dir.path().join("other.key");
    std::fs::copy(&key, &other).unwrap();
    let list = gtk4::gdk::FileList::from_array(&[gio::File::for_path(&other)]);
    assert!(!qconvoy_gtk::keydrop::dropped(frame, &w.key, &list));
    assert_eq!(w.key.text().as_str(), key.to_string_lossy());
    held.release();
    assert!(pump_until(Duration::from_secs(5), || w.key.is_sensitive()));
    for t in gtk4::Window::list_toplevels() {
        if let Ok(t) = t.downcast::<gtk4::Window>()
            && t != *frame.window.upcast_ref::<gtk4::Window>()
        {
            t.destroy();
        }
    }
}

pub fn a_receive_menu_item_returns_the_focus() {
    let f = fixture("recv-bar-focus");
    assert!(menu_item_returns_the_focus(
        &f.app.frame.window,
        &f.app.w.bind,
        "win.zoom-reset"
    ));
}

pub fn the_received_log_keeps_its_cap_and_its_menu() {
    let f = fixture("recv-log");
    let started = std::time::Instant::now();
    for n in 0..=MAX_LOG {
        let msg = landed(f.dir.path(), n);
        f.app.frame.shell.with("test-landed", |c| c.handle(msg));
    }
    println!(
        "gui: {} landed rows posted in {:?}",
        MAX_LOG + 1,
        started.elapsed()
    );
    let w = &f.app.w;
    assert_eq!(w.store.n_items(), u32::try_from(MAX_LOG).unwrap());
    let first = w.store.item(0).unwrap();
    assert_eq!(first.property::<String>("name"), "file-1.txt");
    assert_eq!(
        first.property::<String>("time").len(),
        19,
        "local date and time"
    );
    assert_eq!(first.property::<String>("from"), "127.0.0.1:40000");
    assert_eq!(
        f.app.frame.status.text(),
        format!("Received file-{MAX_LOG}.txt")
    );
    // One selected row enables Show in Folder and Copy Path.
    assert!(!w.copy_path.is_sensitive());
    w.selection.select_item(0, true);
    pump(Duration::from_millis(20));
    assert!(w.copy_path.is_sensitive() && w.show_in_folder.is_sensitive());
    // The keyboard menu opens below the focused row.
    w.table.grab_focus();
    w.table
        .scroll_to(0, None, gtk4::ListScrollFlags::FOCUS, None);
    pump(Duration::from_millis(100));
    for key in ["<Shift>F10", "Menu", "Delete"] {
        assert!(
            shortcuts(w.table.upcast_ref())
                .iter()
                .any(|s| trigger_text(s) == key),
            "{key}"
        );
    }
    let (x, y) = qconvoy_gtk::table::focus_point(&f.app.frame.window, &w.table);
    assert!(
        x > 0.0 && y > 0.0,
        "below the row, not the table's top: {x}, {y}"
    );
    press(&w.table, "Menu");
    assert!(pump_until(Duration::from_secs(2), || w
        .context
        .is_visible()));
    let (_, at) = w.context.pointing_to();
    #[allow(clippy::cast_possible_truncation)]
    let want = (x as i32, y as i32);
    assert_eq!((at.x(), at.y()), want);
    w.context.popdown();
    // Select All of a full log reaches the controller; the task bound holds
    // in a release build.
    let t = std::time::Instant::now();
    w.selection.select_all();
    let took = t.elapsed().max(slowest_turn(Duration::from_millis(400)));
    println!("gui: Select All of {MAX_LOG} rows, longest turn {took:?}");
    if !cfg!(debug_assertions) {
        assert!(took < TASK_BOUND, "Select All took {took:?}");
    }
    assert!(w.remove.is_sensitive() && !w.copy_path.is_sensitive());
    // Cells set no tooltip; a cut one shows its text on hover.
    let mut cells = Vec::new();
    descendants(w.table.upcast_ref(), &mut cells);
    let labels: Vec<&gtk4::Widget> = cells.iter().filter(|c| c.is::<gtk4::Label>()).collect();
    assert!(labels.iter().any(|l| l.has_tooltip()));
    assert!(labels.iter().all(|l| l.tooltip_text().is_none()));
    // Remove from Log on the table key drops the rows; the files stay.
    w.selection.unselect_all();
    w.selection.select_item(1, true);
    pump(Duration::from_millis(20));
    press(&w.table, "Delete");
    pump(Duration::from_millis(20));
    assert_eq!(w.store.n_items(), u32::try_from(MAX_LOG - 1).unwrap());
    assert_eq!(
        w.store.item(1).unwrap().property::<String>("name"),
        "file-3.txt"
    );
}

/// A free loopback port; the controller takes no port 0, so the test binds
/// port 0 once to find one.
pub fn free_port() -> u16 {
    let l = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    l.local_addr().unwrap().port()
}

pub fn the_receiver_runs_and_the_ordered_quit_leaves_no_thread() {
    let f = fixture("recv-quit");
    let w = &f.app.w;
    assert!(pump_until(Duration::from_secs(2), || worker_thread_names()
        .contains(&"watchdog".to_string())));
    w.bind.set_text("127.0.0.1");
    w.port.set_text(&free_port().to_string());
    let key = key_file(f.dir.path());
    let landing = f.dir.path().join("in");
    std::fs::create_dir_all(&landing).unwrap();
    f.app.frame.shell.with("test-fields", |c| {
        c.set_landing(Some(landing.clone()));
        c.set_key_file(Some(key.clone()));
    });
    assert!(pump_until(Duration::from_secs(5), || w
        .receive
        .is_sensitive()));
    w.receive.emit_clicked();
    assert!(pump_until(Duration::from_secs(5), || w.stop.is_sensitive()
        && f.app
            .frame
            .status
            .text()
            .starts_with("Receiving on 127.0.0.1:")));
    assert!(
        !w.bind.is_sensitive(),
        "fields are disabled while receiving"
    );
    assert!(worker_thread_names().contains(&"accept".to_string()));
    f.app.quit();
    assert_eq!(f.app.frame.shell.stop(), Stop::Clean);
    assert!(!f.app.frame.window.is_visible());
    assert!(
        pump_until(Duration::from_secs(2), || worker_thread_names().is_empty()),
        "{:?}",
        worker_thread_names()
    );
}

/// Runs `id` through the window action and waits for its effect.
fn runs(window: &gtk4::ApplicationWindow, status: &gtk4::Label, id: CommandId) {
    let name = qconvoy_gtk::menus::action_name(id);
    let base = name.split("::").next().unwrap();
    assert!(window.lookup_action(base).is_some(), "{name}");
    let title = match handler(id) {
        Handler::Palette => catalog::PALETTE_TITLE,
        Handler::Shortcuts => catalog::SHORTCUTS_TITLE,
        Handler::ShowLog => catalog::LOG_TITLE,
        Handler::CommandLine => "Command-Line Options",
        Handler::Guide => {
            WidgetExt::activate_action(window, &format!("win.{name}"), None).unwrap();
            assert!(
                pump_until(Duration::from_secs(10), || status
                    .text()
                    .starts_with("The user guide is not installed")),
                "{}",
                status.text()
            );
            return;
        }
        _ if id == CommandId::ManageProfiles => catalog::MANAGE_TITLE,
        _ => return,
    };
    WidgetExt::activate_action(window, &format!("win.{name}"), None).unwrap();
    assert!(
        pump_until(Duration::from_secs(2), || toplevel(title).is_some()),
        "{name} opened no {title} window"
    );
    if id == CommandId::CommandLineOptions {
        let shown = toplevel(title).unwrap();
        assert!(find_label(shown.upcast_ref(), "Close").is_some());
    }
    assert_unique_mnemonics(toplevel(title).unwrap().upcast_ref(), title);
    toplevel(title).unwrap().close();
    pump(Duration::from_millis(20));
}

/// The mnemonic letters of the menu bar of `program`.
fn bar_mnemonics(program: Program) -> Vec<char> {
    let bar = qconvoy_gtk::menus::menubar(program);
    (0..bar.n_items())
        .filter_map(|i| {
            bar.item_attribute_value(i, "label", Some(glib::VariantTy::STRING))
                .and_then(|v| v.get::<String>())
        })
        .filter_map(|label| {
            let mut chars = label.chars();
            while let Some(c) = chars.next() {
                if c == '_' {
                    return chars.next().map(|m| m.to_ascii_lowercase());
                }
            }
            None
        })
        .collect()
}

/// The label text and mnemonic of each button and check button under
/// `window` whose label underlines one; `None` when `window` has no button.
fn button_mnemonics(window: &gtk4::Widget) -> Option<Vec<(String, char)>> {
    let mut all = Vec::new();
    descendants(window, &mut all);
    let buttons: Vec<gtk4::Widget> = all
        .into_iter()
        .filter(|w| w.is::<gtk4::Button>() || w.is::<gtk4::CheckButton>())
        .collect();
    if buttons.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    for b in buttons {
        let mut inner = Vec::new();
        descendants(&b, &mut inner);
        for label in inner.iter().filter_map(|w| w.downcast_ref::<gtk4::Label>()) {
            if let Some(m) = label
                .uses_underline()
                .then(|| label.mnemonic_keyval().to_unicode())
                .flatten()
            {
                out.push((label.label().to_string(), m.to_ascii_lowercase()));
            }
        }
    }
    Some(out)
}

/// Fails when two buttons under `window` share a mnemonic.
pub fn assert_unique_mnemonics(window: &gtk4::Widget, what: &str) {
    let mut seen: Vec<(String, char)> = Vec::new();
    for (text, m) in button_mnemonics(window).unwrap_or_default() {
        if let Some((other, _)) = seen.iter().find(|(_, s)| *s == m) {
            panic!("{what}: {text} and {other} share {m}");
        }
        seen.push((text, m));
    }
}

/// Fails when a button or check button under `window` has the mnemonic of
/// a menu-bar menu, which Alt and that letter would press instead, or of
/// another button.
fn button_mnemonics_clear_of_the_bar(window: &gtk4::Widget, program: Program) {
    let bar = bar_mnemonics(program);
    assert_eq!(bar.len(), 4, "{bar:?}");
    let buttons = button_mnemonics(window).expect("the window has buttons");
    for (text, m) in buttons {
        assert!(
            !bar.contains(&m),
            "button {text} shares {m} with the menu bar"
        );
    }
    assert_unique_mnemonics(window, &format!("{program:?}"));
}

pub fn no_button_mnemonic_matches_a_menu_bar_mnemonic() {
    let f = fixture("recv-mnemonics");
    button_mnemonics_clear_of_the_bar(f.app.frame.window.upcast_ref(), Program::Receive);
    let s = super::send_cases::fixture("send-mnemonics");
    button_mnemonics_clear_of_the_bar(s.app.frame.window.upcast_ref(), Program::Send);
}

pub fn every_command_has_a_handler_in_both_programs() {
    let f = fixture("recv-commands");
    for c in keymap::commands(Program::Receive) {
        runs(&f.app.frame.window, &f.app.frame.status, c.id);
    }
    drop(f);
    let s = super::send_cases::fixture("send-commands");
    for c in keymap::commands(Program::Send) {
        runs(&s.app.frame.window, &s.app.frame.status, c.id);
    }
}

pub fn manage_profiles_renders_its_buttons_from_the_controller() {
    let dir = TempDir::new("recv-manage");
    let mut startup = qconvoy_app::load::<ReceiveFields>(Program::Receive, dir.settings());
    for name in ["Alpha", "Beta"] {
        let id = qconvoy_app::profiles::ProfileId::fresh().unwrap();
        startup
            .profiles
            .add(id, name, ReceiveFields::default())
            .unwrap();
    }
    let app = receive::build(&APP.with(Clone::clone), startup);
    app.frame.window.present();
    pump(Duration::from_millis(100));
    WidgetExt::activate_action(&app.frame.window, "win.manage-profiles", None).unwrap();
    assert!(pump_until(Duration::from_secs(2), || toplevel(
        catalog::MANAGE_TITLE
    )
    .is_some()));
    let w = toplevel(catalog::MANAGE_TITLE).unwrap();
    assert_eq!(app.frame.owner(), w, "dialogs open over Manage Profiles");
    let button = |text: &str| {
        let l = find_label(w.upcast_ref(), text).unwrap();
        l.parent().and_downcast::<gtk4::Button>().unwrap()
    };
    assert!(pump_until(Duration::from_secs(2), || button("Rename...")
        .is_sensitive()));
    assert!(button("Import...").is_sensitive());
    // Rename opens its name dialog over Manage Profiles.
    button("Rename...").emit_clicked();
    assert!(pump_until(Duration::from_secs(2), || toplevel(
        "Rename Profile"
    )
    .is_some()));
    let rename = toplevel("Rename Profile").unwrap();
    assert_eq!(rename.transient_for().as_ref(), Some(&w));
    assert_unique_mnemonics(rename.upcast_ref(), "Rename Profile");
    assert_unique_mnemonics(w.upcast_ref(), catalog::MANAGE_TITLE);
    rename.close();
    w.close();
    pump(Duration::from_millis(20));
    app.quit();
    app.frame.window.destroy();
    pump(Duration::from_millis(20));
}
