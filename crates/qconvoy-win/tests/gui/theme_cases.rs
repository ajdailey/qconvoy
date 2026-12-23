//! Win32 cases of the live theme switch: title bars, fields, buttons, the
//! tab strip and the tables of both programs and an open dialog follow a
//! switch each way and an app-mode change under System, with every window,
//! its text and its size kept.

use std::cell::RefCell;
use std::time::Duration;

use qconvoy_app::keymap::CommandId;
use qconvoy_app::prefs::Theme;
use qconvoy_app::send::Add;
use qconvoy_win::icons::{Icon, Icons};
use qconvoy_win::sys::menubar::Read;
use qconvoy_win::sys::{Hwnd, dark, menubar, theme};
use qconvoy_win::theme::Palette;

use super::harness::*;

pub const CASES: [(&str, fn()); 8] = [
    (
        "a_live_switch_restyles_both_programs_and_a_dialog",
        a_live_switch_restyles_both_programs_and_a_dialog,
    ),
    (
        "a_dark_start_returns_fields_and_buttons_to_light",
        a_dark_start_returns_fields_and_buttons_to_light,
    ),
    (
        "system_follows_an_app_mode_change",
        system_follows_an_app_mode_change,
    ),
    (
        "the_menu_bar_follows_every_switch",
        the_menu_bar_follows_every_switch,
    ),
    (
        "scroll_bars_follow_every_switch",
        scroll_bars_follow_every_switch,
    ),
    (
        "a_switch_back_reuses_both_programs_icons",
        a_switch_back_reuses_both_programs_icons,
    ),
    (
        "the_first_switch_renders_no_icon_on_the_ui_thread",
        the_first_switch_renders_no_icon_on_the_ui_thread,
    ),
    (
        "a_switch_before_the_icons_render_waits_for_them",
        a_switch_before_the_icons_render_waits_for_them,
    ),
];

/// Highest mean luminance of a control drawn dark: `#202020` to `#333333`
/// with light text.
const DARK_MAX: f64 = 0.3;
/// Lowest mean luminance of a control drawn light.
const LIGHT_MIN: f64 = 0.65;

/// Asserts that `control` draws on the `dark` side.
fn assert_side(control: Hwnd, dark: bool, what: &str) {
    let l = dark::luminance(control).unwrap_or_else(|| panic!("{what}: no pixels"));
    if dark {
        assert!(l < DARK_MAX, "{what} reads {l:.2}, not dark");
    } else {
        assert!(l > LIGHT_MIN, "{what} reads {l:.2}, not light");
    }
}

fn assert_title(window: Hwnd, dark: bool, what: &str) {
    assert_eq!(theme::dark_title(window), dark, "{what} title bar");
}

/// The first child of `window` of class `class`.
fn child_of(window: Hwnd, class: &str) -> Hwnd {
    window
        .children()
        .into_iter()
        .find(|c| c.class().eq_ignore_ascii_case(class))
        .unwrap_or_else(|| panic!("no {class}"))
}

/// Runs `open` and returns the dialog it added to `dialogs`.
fn open_dialog(dialogs: &RefCell<Vec<Hwnd>>, open: impl FnOnce()) -> Hwnd {
    let live = || -> Vec<Hwnd> {
        dialogs
            .borrow()
            .iter()
            .copied()
            .filter(|d| d.exists())
            .collect()
    };
    let before = live();
    open();
    assert!(pump_until(Duration::from_secs(5), || live().len() > before.len()));
    live().into_iter().find(|d| !before.contains(d)).unwrap()
}

/// Resets the simulated app mode when a case ends, failed or not.
struct SimulatedMode;

impl Drop for SimulatedMode {
    fn drop(&mut self) {
        qconvoy_win::theme::simulate_system(None);
    }
}

fn a_live_switch_restyles_both_programs_and_a_dialog() {
    let r = fixture("live-receive");
    let s = send_fixture("live-send");
    let (rw, sw) = (&r.app.w, &s.app.w);
    rw.bind.set_text("127.0.0.1");
    sw.host.set_text("mock-host.example");
    let shortcuts = open_dialog(&r.app.frame.dialogs, || {
        r.app.run_command(CommandId::KeyboardShortcuts)
    });
    let dialog_table = child_of(shortcuts, "SysListView32");
    let rects = (r.app.frame.window.window_rect(), shortcuts.window_rect());
    for dark_side in [true, false, true, false] {
        let id = if dark_side {
            CommandId::ThemeDark
        } else {
            CommandId::ThemeLight
        };
        r.app.run_command(id);
        s.app.run_command(id);
        pump(Duration::from_millis(20));
        let side = if dark_side { "dark" } else { "light" };
        assert_title(r.app.frame.window, dark_side, &format!("Receive {side}"));
        assert_title(shortcuts, dark_side, &format!("Keyboard Shortcuts {side}"));
        assert_title(s.app.frame.window, dark_side, &format!("Send {side}"));
        assert_side(rw.bind, dark_side, &format!("Receive address field {side}"));
        assert_side(
            rw.browse_landing,
            dark_side,
            &format!("Receive Browse {side}"),
        );
        assert_side(rw.table, dark_side, &format!("Received log {side}"));
        assert_side(
            dialog_table,
            dark_side,
            &format!("Keyboard Shortcuts table {side}"),
        );
        assert_side(sw.host, dark_side, &format!("Send host field {side}"));
        assert_side(sw.add_files, dark_side, &format!("Send Add Files {side}"));
        assert_side(sw.tabs, dark_side, &format!("Send tab strip {side}"));
        assert_side(sw.table, dark_side, &format!("Send table {side}"));
        assert_eq!(
            dark::tab_colors_set(sw.tabs),
            dark_side,
            "tab strip paint {side}"
        );
        assert_eq!(
            dark::header_text_set(sw.table),
            dark_side,
            "header text {side}"
        );
        assert_eq!(
            dark::header_text_set(dialog_table),
            dark_side,
            "dialog header text {side}"
        );
    }
    assert!(shortcuts.exists(), "the dialog stays open");
    assert_eq!(rw.bind.text(), "127.0.0.1");
    assert_eq!(sw.host.text(), "mock-host.example");
    assert_eq!(
        (r.app.frame.window.window_rect(), shortcuts.window_rect()),
        rects
    );
    shortcuts.close();
    drop(r);
    drop(s);
    assert!(
        pump_until(Duration::from_secs(10), || worker_thread_names().is_empty()),
        "threads left: {:?}",
        worker_thread_names()
    );
}

fn a_dark_start_returns_fields_and_buttons_to_light() {
    let r = fixture_with("dark-start", Theme::Dark);
    let s = send_fixture_with("dark-start-send", Theme::Dark);
    let (rw, sw) = (&r.app.w, &s.app.w);
    rw.bind.set_text("127.0.0.1");
    assert_side(rw.bind, true, "address field at a dark start");
    assert_side(sw.add_files, true, "Add Files at a dark start");
    r.app.run_command(CommandId::ThemeLight);
    s.app.run_command(CommandId::ThemeLight);
    pump(Duration::from_millis(20));
    assert_title(r.app.frame.window, false, "Receive after Dark to Light");
    assert_side(
        rw.bind,
        false,
        "address field holding text after Dark to Light",
    );
    assert_side(rw.browse_landing, false, "Browse after Dark to Light");
    assert_side(sw.add_files, false, "Add Files after Dark to Light");
    assert_side(sw.text, false, "Text tab field after Dark to Light");
    assert_side(sw.table, false, "empty Send table after Dark to Light");
}

fn system_follows_an_app_mode_change() {
    let _reset = SimulatedMode;
    qconvoy_win::theme::simulate_system(Some(false));
    let r = fixture_with("system-receive", Theme::System);
    let s = send_fixture_with("system-send", Theme::System);
    let palette = open_dialog(&s.app.frame.dialogs, || {
        s.app.run_command(CommandId::CommandPalette)
    });
    assert_title(s.app.frame.window, false, "Send under a light app mode");
    for dark_side in [true, false] {
        qconvoy_win::theme::simulate_system(Some(dark_side));
        dark::send_color_set_change(r.app.frame.window);
        dark::send_color_set_change(s.app.frame.window);
        pump(Duration::from_millis(20));
        let side = if dark_side { "dark" } else { "light" };
        assert_title(r.app.frame.window, dark_side, &format!("Receive {side}"));
        assert_title(s.app.frame.window, dark_side, &format!("Send {side}"));
        assert_title(palette, dark_side, &format!("palette {side}"));
        assert_side(r.app.w.bind, dark_side, &format!("Receive field {side}"));
        assert_side(s.app.w.browse, dark_side, &format!("Send Browse {side}"));
        assert_side(
            child_of(palette, "Edit"),
            dark_side,
            &format!("palette filter {side}"),
        );
    }
    // An explicit theme holds against the app mode; the mode is set with
    // it, so no case keeps a dark mode through a switch to Light.
    qconvoy_win::theme::simulate_system(Some(true));
    palette.close();
    r.app.run_command(CommandId::ThemeLight);
    dark::send_color_set_change(r.app.frame.window);
    pump(Duration::from_millis(20));
    assert_title(r.app.frame.window, false, "Light under a dark app mode");
    assert_side(r.app.w.bind, false, "Light field under a dark app mode");
}

/// One step of a switch sequence: a command, an app mode with its
/// `WM_SETTINGCHANGE`, and the side the bar then shows.
type Step = (Option<CommandId>, Option<bool>, bool);

fn assert_read(read: (f64, f64), dark_side: bool, what: &str) {
    let (bar, line) = read;
    println!("  {what}: bar {bar:.2}, line {line:.2}");
    if dark_side {
        assert!(bar < DARK_MAX, "{what}: bar reads {bar:.2}, not dark");
        assert!(line < DARK_MAX, "{what}: line reads {line:.2}, not dark");
    } else {
        assert!(bar > LIGHT_MIN, "{what}: bar reads {bar:.2}, not light");
        assert!(line > LIGHT_MIN, "{what}: line reads {line:.2}, not light");
    }
}

/// Asserts `window`'s bar side from its drawing, its `WM_PRINT` pixels
/// and, where the runner's screen shows the window, the screen's; returns
/// the number of screen reads.
fn assert_bar(window: Hwnd, dark_side: bool, what: &str) -> usize {
    assert_eq!(
        menubar::bar_colors_set(window),
        dark_side,
        "{what}: bar drawing"
    );
    let printed = menubar::bar_luminance(window, Read::Printed).expect("a menu bar");
    assert_read(printed, dark_side, &format!("{what}, printed"));
    menubar::show_on_top(window);
    pump(Duration::from_millis(50));
    if !menubar::bar_on_screen(window) {
        return 0;
    }
    let screen = menubar::bar_luminance(window, Read::Screen).expect("a menu bar");
    assert_read(screen, dark_side, &format!("{what}, screen"));
    1
}

fn the_menu_bar_follows_every_switch() {
    let _reset = SimulatedMode;
    let mut screen = 0;
    for (start, first, second) in [
        (Theme::Dark, CommandId::ThemeLight, CommandId::ThemeDark),
        (Theme::Light, CommandId::ThemeDark, CommandId::ThemeLight),
    ] {
        qconvoy_win::theme::simulate_system(Some(false));
        let r = fixture_with("bar-receive", start);
        let s = send_fixture_with("bar-send", start);
        let windows = [
            ("Receive", r.app.frame.window),
            ("Send", s.app.frame.window),
        ];
        let started = start == Theme::Dark;
        // Three explicit switches, then System: a dark app mode first holds
        // under the explicit theme, then System follows it each way.
        let steps: [Step; 8] = [
            (None, None, started),
            (Some(first), None, !started),
            (Some(second), None, started),
            (Some(first), None, !started),
            (None, Some(true), !started),
            (Some(CommandId::ThemeSystem), None, true),
            (None, Some(false), false),
            (None, Some(true), true),
        ];
        for (n, (command, mode, dark_side)) in steps.into_iter().enumerate() {
            if let Some(mode) = mode {
                qconvoy_win::theme::simulate_system(Some(mode));
            }
            if let Some(id) = command {
                r.app.run_command(id);
                s.app.run_command(id);
            }
            if mode.is_some() {
                dark::send_color_set_change(r.app.frame.window);
                dark::send_color_set_change(s.app.frame.window);
            }
            pump(Duration::from_millis(20));
            for (name, window) in windows {
                screen += assert_bar(
                    window,
                    dark_side,
                    &format!("{name} from {start:?}, step {n}"),
                );
            }
        }
    }
    println!("  {screen} of 32 bar reads from the screen; every step printed");
}

/// Asserts that every control in `list` shows a scroll bar on the `dark`
/// side.
fn assert_scroll_bars(list: &[(Hwnd, &str)], dark: bool, step: &str) {
    for (c, what) in list {
        let read = if what.ends_with("horizontal") {
            qconvoy_win::sys::gdi::hscroll_bar_luminance
        } else {
            qconvoy_win::sys::gdi::scroll_bar_luminance
        };
        let l = read(*c).unwrap_or_else(|| panic!("{what} {step}: no pixels"));
        println!("  {what} {step}: scroll bar {l:.2}");
        if dark {
            assert!(
                l < DARK_MAX,
                "{what} {step}: scroll bar reads {l:.2}, not dark"
            );
        } else {
            assert!(
                l > LIGHT_MIN,
                "{what} {step}: scroll bar reads {l:.2}, not light"
            );
        }
    }
}

fn scroll_bars_follow_every_switch() {
    for start in [Theme::Dark, Theme::Light] {
        let r = fixture_with("scroll-receive", start);
        let s = send_fixture_with("scroll-send", start);
        for n in 0..60 {
            r.app.frame.post(landed(r.dir.path(), n));
        }
        let one = send_rows(s.dir.path(), &["scroll.txt"]).pop().unwrap();
        s.app.frame.shell.with("test-add", |c| {
            c.handle(qconvoy_app::send::SendMsg::Added(Add {
                seq: None,
                at: None,
                rows: vec![one; 60],
                errors: Vec::new(),
                done: 0,
            }));
        });
        s.app.w.text.set_text(&"line\r\n".repeat(200));
        pump(Duration::from_millis(100));
        let shortcuts = open_dialog(&s.app.frame.dialogs, || {
            s.app.run_command(CommandId::KeyboardShortcuts);
        });
        let log = open_dialog(&r.app.frame.dialogs, || {
            r.app.run_command(CommandId::ShowLog);
        });
        let list = [
            (r.app.w.table, "Received log"),
            (s.app.w.table, "Send table"),
            (s.app.w.text, "Text tab"),
            (child_of(shortcuts, "SysListView32"), "Keyboard Shortcuts"),
            (child_of(log, "Edit"), "Show Log"),
            (child_of(log, "Edit"), "Show Log horizontal"),
        ];
        let at = format!("from a {start:?} start");
        assert_scroll_bars(&list, start == Theme::Dark, &at);
        for (id, dark) in [
            (CommandId::ThemeDark, true),
            (CommandId::ThemeLight, false),
            (CommandId::ThemeDark, true),
        ] {
            r.app.run_command(id);
            s.app.run_command(id);
            pump(Duration::from_millis(50));
            assert_scroll_bars(&list, dark, &format!("{at} after {id:?}"));
        }
        shortcuts.post_close();
        log.post_close();
        pump(Duration::from_millis(20));
    }
}

fn a_switch_back_reuses_both_programs_icons() {
    let r = fixture("icons-receive");
    let s = send_fixture("icons-send");
    let switch = |id| {
        r.app.run_command(id);
        s.app.run_command(id);
        pump(Duration::from_millis(20));
    };
    let held = || {
        (
            r.app.frame.current.icons().bytes(),
            s.app.frame.current.icons().bytes(),
        )
    };
    // The worker's render of both inks lands first, so only handles grow.
    assert!(pump_until(Duration::from_secs(10), || {
        r.app.frame.current.icons().render().is_none()
            && s.app.frame.current.icons().render().is_none()
    }));
    switch(CommandId::ThemeDark);
    switch(CommandId::ThemeLight);
    let both = held();
    switch(CommandId::ThemeDark);
    switch(CommandId::ThemeLight);
    assert_eq!(held(), both, "a switch back renders nothing new");
    let side = r.app.frame.current.icons().side();
    println!(
        "icon cache at {side} px: Receive {} bytes, Send {} bytes",
        both.0, both.1
    );
    assert!(both.0 > 0 && both.1 > 0);
}

fn the_first_switch_renders_no_icon_on_the_ui_thread() {
    let f = fixture("icons-worker");
    let icons = || f.app.frame.current.icons();
    assert!(
        pump_until(Duration::from_secs(10), || icons().render().is_none()),
        "the worker's render did not arrive"
    );
    let before = icons().ui_renders();
    f.app.run_command(CommandId::ThemeDark);
    pump(Duration::from_millis(20));
    assert!(icons().dark());
    assert_eq!(
        icons().ui_renders(),
        before,
        "icons rendered on the UI thread"
    );
}

/// A switch while the cache lacks its icons renders none on the UI thread;
/// they apply when the worker's render lands. An empty cache stands in for a
/// render still running on a loaded runner, where re-rendering every icon on
/// the UI thread took 214 ms.
fn a_switch_before_the_icons_render_waits_for_them() {
    let f = fixture("icons-wait");
    let frame = &f.app.frame;
    let icons = || frame.current.icons();
    assert!(
        pump_until(Duration::from_secs(10), || icons().render().is_none()),
        "the worker's render did not arrive"
    );
    let menus_dark = qconvoy_win::theme::menus_dark();
    let old = frame.current.replace(
        Palette::new(false),
        Icons::new(false, menus_dark, frame.window.dpi()),
    );
    let before = icons().ui_renders();
    f.app.run_command(CommandId::ThemeDark);
    pump(Duration::from_millis(20));
    assert!(icons().dark());
    assert_eq!(
        icons().ui_renders(),
        before,
        "icons rendered on the UI thread"
    );
    // Every pixel square of both inks, then the menu bitmaps and button
    // icons made from them once the switch applies.
    let side = usize::try_from(icons().side()).unwrap();
    let pixels = side * side * 4 * Icon::ALL.len() * 2;
    assert!(
        pump_until(Duration::from_secs(30), || icons().ready()
            && icons().bytes() > pixels),
        "the icons were not applied when the render landed"
    );
    assert_eq!(
        icons().ui_renders(),
        before,
        "icons rendered on the UI thread"
    );
    drop(f);
    drop(old);
}
