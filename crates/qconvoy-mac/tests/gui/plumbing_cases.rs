//! Display cases of the shared plumbing: watchdog, menus, theme, busy
//! display, About, the frame's commands, the palette, Preferences, the
//! ordered quit.

use std::rc::Rc;
use std::time::Duration;

use objc2::Message;
use objc2_app_kit::{
    NSButton, NSControlStateValueOn, NSImageView, NSPopUpButton, NSTableView, NSTextField, NSView,
    NSWindow,
};
use qconvoy_app::catalog;
use qconvoy_app::enablement::Reason;
use qconvoy_app::keymap::{self, CommandId, KeyForm, Program, Scope, display};
use qconvoy_app::labels::{self, Control};
use qconvoy_app::receive::ReceiveControl;
use qconvoy_app::watchdog::record::{self, Kind, Mark};
use qconvoy_mac::frame::{Handler, MainWindow, handler};
use qconvoy_mac::lifecycle::Stop;
use qconvoy_mac::receive::App;
use qconvoy_mac::{menus, sys};

use super::harness::*;

/// Every view under `v`, depth first.
pub fn descendants(v: &NSView, out: &mut Vec<objc2::rc::Retained<NSView>>) {
    out.push(v.retain());
    for c in v.subviews().iter() {
        descendants(&c, out);
    }
}

/// The views of `T` under `window`'s content view.
pub fn find<T: objc2::Message + objc2::DowncastTarget>(
    window: &NSWindow,
) -> Vec<objc2::rc::Retained<T>> {
    let mut all = Vec::new();
    if let Some(c) = window.contentView() {
        descendants(&c, &mut all);
    }
    all.into_iter()
        .filter_map(|v| v.downcast::<T>().ok())
        .collect()
}

/// True for the Preferences item's title: AppKit shows an item titled
/// "Preferences..." with `Cmd+,` as "Settings" plus its ellipsis on macOS
/// 13 and later (measured on the macOS 15 runners).
pub fn is_preferences(title: &str) -> bool {
    title == catalog::PREFERENCES_MENU || title == "Settings\u{2026}"
}

/// The button titled `title` under `window`.
pub fn button(window: &NSWindow, title: &str) -> objc2::rc::Retained<NSButton> {
    find::<NSButton>(window)
        .into_iter()
        .find(|b| b.title().to_string() == display(title))
        .unwrap_or_else(|| panic!("no {title} button"))
}

pub fn the_watchdog_starts_after_the_first_display() {
    let f = fixture("watchdog");
    pump(Duration::from_secs(1));
    let late = record::since(&Mark::default(), Kind::Probe);
    assert!(late.is_empty(), "a normal start logs no stall: {late:#?}");
    // Longer than the probe period plus the bound: a probe is posted and
    // goes late inside the block wherever the period stands.
    std::thread::sleep(Duration::from_millis(600));
    assert!(
        pump_until(Duration::from_secs(2), || {
            !record::since(&Mark::default(), Kind::Probe).is_empty()
        }),
        "a blocked run loop logs one"
    );
    drop(f);
}

pub fn menus_cover_the_keymap() {
    let f = fixture("menus");
    let items = &f.app.frame.items;
    for c in keymap::commands(Program::Receive) {
        let item = items
            .iter()
            .find(|(id, _)| *id == c.id)
            .map(|(_, i)| i.clone())
            .unwrap_or_else(|| panic!("no item for {:?}", c.id));
        let want = c
            .keys_for(KeyForm::Mac)
            .filter(|_| c.scope == Scope::Window)
            .map(menus::key_equivalent);
        let got = item.keyEquivalent().to_string();
        match want {
            Some((key, mask)) => {
                assert_eq!(got, key, "{:?}", c.id);
                assert_eq!(item.keyEquivalentModifierMask(), mask, "{:?}", c.id);
            }
            None => assert_eq!(got, "", "{:?} takes no key equivalent", c.id),
        }
        assert!(
            item.image().is_some() || item.offStateImage().is_some(),
            "{:?} has an icon",
            c.id
        );
    }
    // The application menu holds About, Preferences, Hide and Quit, named
    // with the display name.
    let bar = sys::app().mainMenu().unwrap();
    let app_menu = bar.itemAtIndex(0).unwrap().submenu().unwrap();
    let titles: Vec<String> = app_menu
        .itemArray()
        .iter()
        .map(|i| i.title().to_string())
        .collect();
    for want in [
        "About QConvoy Receive",
        "Hide QConvoy Receive",
        "Quit QConvoy Receive",
    ] {
        assert!(titles.iter().any(|t| t == want), "{want} in {titles:?}");
    }
    assert!(
        titles.iter().any(|t| is_preferences(t)),
        "Preferences in {titles:?}"
    );
    let tops: Vec<String> = bar
        .itemArray()
        .iter()
        .skip(1)
        .map(|i| i.title().to_string())
        .collect();
    assert_eq!(tops, ["File", "Edit", "View", "Help"]);
}

pub fn theme_switches_at_run_time() {
    let f = fixture("theme");
    let state = |id: CommandId| {
        f.app
            .frame
            .items
            .iter()
            .find(|(i, _)| *i == id)
            .map(|(_, it)| it.state() == NSControlStateValueOn)
    };
    for (id, dark) in [(CommandId::ThemeDark, true), (CommandId::ThemeLight, false)] {
        (f.app.frame.run)(id);
        assert!(pump_until(Duration::from_secs(2), || sys::is_dark(
            &f.app.frame.content
        ) == dark));
        assert_eq!(state(id), Some(true));
    }
    (f.app.frame.run)(CommandId::ThemeSystem);
    wait_for(|| {
        holds(
            sys::app().appearance().is_some(),
            false,
            "an appearance set under System",
        )
    });
    assert_eq!(state(CommandId::ThemeSystem), Some(true));
}

pub fn a_busy_worker_shows_busy_with_receive_disabled() {
    let held = held_fetch();
    let fetch = held.clone();
    let f = fixture_with("busy", |s| s.fetch = fetch);
    (f.app.frame.run)(CommandId::CheckForUpdates);
    wait_for(|| holds(f.app.frame.busy_shown(), true, "busy shown"));
    assert_eq!(
        tooltip(&f.app.w.generate_key),
        labels::tooltip(
            Program::Receive,
            Control::Receive(ReceiveControl::GenerateKey),
            KeyForm::Mac,
            Err(Reason::Busy)
        )
    );
    held.release();
    assert!(pump_until(Duration::from_secs(5), || !f
        .app
        .frame
        .busy_shown()));
    assert!(f.app.w.generate_key.isEnabled());
    // The failed check opens the update dialog.
    let s = sheet(&f.app.frame.window).expect("the update dialog");
    assert_eq!(sheet_title(&s), catalog::UPDATE_TITLE);
}

pub fn about_opens_with_the_program_icon() {
    let f = fixture("about");
    (f.app.frame.run)(CommandId::About);
    let s = sheet(&f.app.frame.window).expect("About opens as a sheet");
    assert!(sheet_title(&s).starts_with("QConvoy Receive "));
    let icons = find::<NSImageView>(&s);
    assert!(
        icons
            .iter()
            .any(|v| v.image().is_some_and(|i| i.size().width == 48.0)),
        "the 48 pt program icon"
    );
    sys::fire(&button(&s, catalog::COPY_DETAILS));
    let copied = sys::pasted_text().unwrap_or_default();
    assert!(copied.contains("QConvoy Receive"), "{copied}");
    // Escape closes.
    sys::cancel_operation(&s);
    assert!(pump_until(Duration::from_secs(2), || f
        .app
        .frame
        .window
        .attachedSheet()
        .is_none()));
}

/// Runs `id` and checks that a sheet titled `title` opens, then ends it.
fn opens_sheet(app: &Rc<App>, id: CommandId, title: &str) {
    (app.frame.run)(id);
    let s = sheet(&app.frame.window).unwrap_or_else(|| panic!("{id:?} opens a sheet"));
    assert_eq!(sheet_title(&s), title, "{id:?}");
    end_sheets(&app.frame.window);
}

pub fn every_command_has_a_handler() {
    let f = fixture("handlers");
    for c in keymap::commands(Program::Receive) {
        assert!(
            f.app.frame.items.iter().any(|(id, _)| *id == c.id),
            "{:?}",
            c.id
        );
        match handler(c.id) {
            Handler::Palette => opens_sheet(&f.app, c.id, catalog::PALETTE_TITLE),
            Handler::Shortcuts => opens_sheet(&f.app, c.id, catalog::SHORTCUTS_TITLE),
            Handler::ShowLog => opens_sheet(&f.app, c.id, catalog::LOG_TITLE),
            Handler::CommandLine => opens_sheet(&f.app, c.id, &display(catalog::command(c.id))),
            Handler::Guide => {
                (f.app.frame.run)(c.id);
                let guide = qconvoy_mac::frame::guide_path(&f.dir.settings().install_dir);
                let missing = catalog::guide_missing(&guide.to_string_lossy());
                wait_for(|| equals(text(&f.app.frame.status), missing.clone(), "the status"));
            }
            Handler::Responder(_) | Handler::Program | Handler::Controller => {}
        }
    }
    // Copy and Paste reach the focused field.
    let bind = &f.app.w.bind;
    bind.setStringValue(&objc2_foundation::NSString::from_str("127.0.0.1"));
    assert!(f.app.frame.window.makeFirstResponder(Some(bind)));
    sys::send_action(&f.app.frame.window, "selectAll:");
    (f.app.frame.run)(CommandId::Copy);
    assert_eq!(sys::pasted_text().as_deref(), Some("127.0.0.1"));
}

pub fn the_palette_filters_and_runs_a_command() {
    let f = fixture("palette");
    (f.app.frame.run)(CommandId::CommandPalette);
    let s = sheet(&f.app.frame.window).expect("the palette");
    let filter = find::<NSTextField>(&s)
        .into_iter()
        .find(|t| t.isEditable())
        .expect("the filter field");
    let list = find::<NSTableView>(&s)
        .into_iter()
        .next()
        .expect("the palette list");
    let all = list.numberOfRows();
    assert!(sys::type_text(&s, &filter, "keyboard sh"));
    wait_for(|| {
        let rows = list.numberOfRows();
        holds(
            rows > 0 && rows < all,
            true,
            &format!("{rows} of {all} rows filtered"),
        )
    });
    sys::do_command(&s, "insertNewline:");
    assert!(pump_until(Duration::from_secs(2), || {
        f.app
            .frame
            .window
            .attachedSheet()
            .is_some_and(|w| sheet_title(&w) == catalog::SHORTCUTS_TITLE)
    }));
}

pub fn preferences_run_their_commands() {
    let f = fixture("settings");
    qconvoy_mac::settings::open(&f.app.frame);
    let s = sheet(&f.app.frame.window).expect("Preferences");
    assert_eq!(sheet_title(&s), catalog::PREFERENCES_TITLE);
    assert!(
        find::<NSPopUpButton>(&s).is_empty(),
        "Theme is in View only"
    );
    let at_startup = button(&s, catalog::command(CommandId::ReceiveAtStartup));
    sys::fire(&at_startup);
    assert!(pump_until(Duration::from_secs(2), || {
        f.app
            .frame
            .checks
            .borrow()
            .get(&CommandId::ReceiveAtStartup)
            == Some(&true)
            && at_startup.state() == NSControlStateValueOn
            && f.app.w.at_startup.state() == NSControlStateValueOn
    }));
    sys::fire(&at_startup);
    end_sheets(&f.app.frame.window);
    // Debug Log File is a checkable Help item.
    let help = sys::app().mainMenu().unwrap().itemAtIndex(4).unwrap();
    let titles: Vec<String> = help
        .submenu()
        .unwrap()
        .itemArray()
        .iter()
        .map(|i| i.title().to_string())
        .collect();
    let debug = display(catalog::command(CommandId::DebugLogFile));
    assert!(titles.contains(&debug), "{debug} in {titles:?}");
}

pub fn the_ordered_quit_is_clean_and_idempotent() {
    let f = fixture("quit");
    f.app.frame.quit();
    f.app.frame.quit();
    assert!(f.app.frame.quitting());
    assert_eq!(f.app.frame.shell.stop(), Stop::Clean);
    assert!(!f.app.frame.window.isVisible());
}

pub fn sigterm_closes_the_window_through_the_ordered_quit() {
    let f = fixture("sigterm");
    qconvoy_mac::lifecycle::watch_signals(Rc::downgrade(&f.app), <App as MainWindow>::close_window);
    qconvoy_sys::stop::request_stop(std::process::id(), qconvoy_sys::stop::StopEvent::Terminate)
        .unwrap();
    assert!(pump_until(Duration::from_secs(3), || f
        .app
        .frame
        .quitting()));
    assert_eq!(f.app.frame.shell.stop(), Stop::Clean);
}

pub fn return_closes_show_log_from_its_text() {
    let f = fixture("log-return");
    (f.app.frame.run)(CommandId::ShowLog);
    let s = sheet(&f.app.frame.window).expect("Show Log opens");
    let text = find::<objc2_app_kit::NSTextView>(&s)
        .into_iter()
        .next()
        .expect("the log text");
    assert!(s.makeFirstResponder(Some(&text)));
    sys::do_command(&s, "insertNewline:");
    assert!(
        pump_until(Duration::from_secs(2), || f
            .app
            .frame
            .window
            .attachedSheet()
            .is_none()),
        "Return in the log text runs Close"
    );
}

pub fn window_tabbing_is_off() {
    let f = fixture("tabbing");
    assert!(!NSWindow::allowsAutomaticWindowTabbing(sys::mtm()));
    let bar = sys::app().mainMenu().expect("a menu bar");
    let view = bar
        .itemArray()
        .iter()
        .find(|i| i.title().to_string() == display(keymap::menu_label(keymap::Menu::View)))
        .and_then(|i| i.submenu())
        .expect("a View menu");
    view.update();
    for item in view.itemArray().iter() {
        let action = item
            .action()
            .map(|s| s.name().to_string_lossy().into_owned())
            .unwrap_or_default();
        assert!(
            !action.starts_with("toggleTab"),
            "View holds AppKit's {action}"
        );
    }
    drop(f);
}

/// The watchdog's lines since `from` lines of the log ring.
fn watchdog_lines(from: usize) -> Vec<String> {
    qconvoy_app::logs::get()
        .map(|l| l.lines())
        .unwrap_or_default()
        .into_iter()
        .skip(from)
        .filter(|l| l.contains("UI loop") || l.contains("UI task") || l.contains("parts of"))
        .collect()
}

fn ring_len() -> usize {
    qconvoy_app::logs::get().map_or(0, |l| l.lines().len())
}

/// An unset role lets AppKit insert the full-screen button mid-display,
/// which ended the process in the idle case (an `NSGenericException`).
pub fn every_window_sets_its_full_screen_role() {
    use objc2_app_kit::NSWindowCollectionBehavior as B;
    let f = fixture("full-screen");
    let main = f.app.frame.window.collectionBehavior();
    assert!(main.contains(B::FullScreenPrimary | B::FullScreenAllowsTiling));
    (f.app.frame.run)(CommandId::About);
    let s = sheet(&f.app.frame.window).expect("About opens as a sheet");
    assert!(
        s.collectionBehavior()
            .contains(B::FullScreenAuxiliary | B::FullScreenDisallowsTiling)
    );
}

pub fn an_idle_window_runs_every_probe() {
    let f = fixture("idle");
    pump(Duration::from_secs(1));
    let from = ring_len();
    pump(Duration::from_secs(5));
    let shown = watchdog_lines(from);
    let from = ring_len();
    // Markers that place a crash in this case before, during or after the
    // hidden spell (two aborts here, CI 46798414981 and 46956831827).
    println!("gui: idle: hiding");
    sys::app().hide(None);
    pump(Duration::from_secs(15));
    println!("gui: idle: unhiding");
    let hidden = watchdog_lines(from);
    sys::app().unhide(None);
    f.app.frame.window.makeKeyAndOrderFront(None);
    pump(Duration::from_millis(200));
    for l in &shown {
        println!("gui: idle shown: {l}");
    }
    for l in &hidden {
        println!("gui: idle hidden: {l}");
    }
    println!(
        "gui: idle watchdog lines: {} shown, {} hidden",
        shown.len(),
        hidden.len()
    );
}
