//! Win32 cases of the shared window code: button mnemonics clear of the
//! menu bar, sizes within the work area, menu states, tooltips over
//! disabled controls, Manage Profiles with no profile, accessible names and
//! Tab stops.

use std::sync::Arc;
use std::time::Duration;

use qconvoy_app::catalog;
use qconvoy_app::enablement::Reason;
use qconvoy_app::fields::SendFields;
use qconvoy_app::keymap::{self, CommandId, Program};
use qconvoy_app::labels::{self, Control, Part};
use qconvoy_app::prefs::{Theme, WindowSize};
use qconvoy_app::receive::ReceiveControl;
use qconvoy_app::send::SendControl;
use qconvoy_win::menus::{self, Commands};
use qconvoy_win::sys::menu::Menu;
use qconvoy_win::sys::{Hwnd, Rect, controls, theme, window};

use super::harness::*;

pub const CASES: [(&str, fn()); 7] = [
    (
        "no_button_mnemonic_matches_a_menu_bar_mnemonic",
        no_button_mnemonic_matches_a_menu_bar_mnemonic,
    ),
    (
        "windows_and_dialogs_fit_the_work_area",
        windows_and_dialogs_fit_the_work_area,
    ),
    (
        "context_menu_items_take_their_state",
        context_menu_items_take_their_state,
    ),
    (
        "the_staging_reset_tip_names_its_state",
        the_staging_reset_tip_names_its_state,
    ),
    (
        "manage_profiles_disables_row_buttons_with_no_profile",
        manage_profiles_disables_row_buttons_with_no_profile,
    ),
    (
        "browse_buttons_and_tables_carry_their_names",
        browse_buttons_and_tables_carry_their_names,
    ),
    (
        "the_fingerprint_is_a_tab_stop",
        the_fingerprint_is_a_tab_stop,
    ),
];

fn inside(r: Rect, work: Rect) -> bool {
    r.x >= work.x
        && r.y >= work.y
        && r.x.saturating_add(r.w) <= work.x.saturating_add(work.w)
        && r.y.saturating_add(r.h) <= work.y.saturating_add(work.h)
}

const HUGE: WindowSize = WindowSize {
    width: 20_000,
    height: 20_000,
};

fn windows_and_dialogs_fit_the_work_area() {
    let dir = TempDir::new("fit-receive");
    let fetch = Arc::new(HeldFetch::default());
    let mut s = startup(dir.path(), Theme::Light, Arc::clone(&fetch));
    s.prefs.window = Some(HUGE);
    let r = Fixture {
        app: qconvoy_win::receive::build(s),
        fetch,
        dir,
    };
    let hwnd = r.app.frame.window;
    assert!(
        inside(hwnd.window_rect(), hwnd.work_area()),
        "{:?} in {:?}",
        hwnd.window_rect(),
        hwnd.work_area()
    );
    for id in [CommandId::KeyboardShortcuts, CommandId::CommandPalette] {
        r.app.run_command(id);
        let open = || {
            r.app
                .frame
                .dialogs
                .borrow()
                .iter()
                .copied()
                .find(|d| d.exists())
        };
        assert!(pump_until(Duration::from_secs(5), || open().is_some()));
        let d = open().unwrap();
        assert!(
            inside(d.window_rect(), d.work_area()),
            "{id:?}: {:?} in {:?}",
            d.window_rect(),
            d.work_area()
        );
        d.close();
        wait_for(|| holds(d.exists(), false, &format!("the {id:?} dialog")));
    }
    drop(r);
    let dir = TempDir::new("fit-send");
    let fetch = Arc::new(HeldFetch::default());
    let mut s =
        startup_of::<SendFields>(Program::Send, dir.path(), Theme::Light, Arc::clone(&fetch));
    s.prefs.window = Some(HUGE);
    let f = SendFixture {
        app: qconvoy_win::send::build(s),
        fetch,
        dir,
    };
    let hwnd = f.app.frame.window;
    assert!(inside(hwnd.window_rect(), hwnd.work_area()));
    // The minimum size fits a 1008 px work area at 150 %: 1.5 times the
    // 96 DPI minimum, which the font's metrics set.
    let (_, min_h) = f.app.w.min_size(&f.app.frame);
    let scale = i64::from(hwnd.dpi());
    let at_150 = i64::from(min_h) * 144 / scale.max(1);
    assert!(at_150 < 900, "minimum client height {at_150} px at 150 %");
}

fn context_menu_items_take_their_state() {
    let f = fixture("menu-states");
    let commands = Commands::new(Program::Receive);
    let icons = f.app.frame.current.icons();
    let states = vec![
        (CommandId::ShowInFolder, Ok(()), None),
        (CommandId::CopyPath, Err(Reason::NotOneRow), None),
        (CommandId::RemoveFromLog, Ok(()), None),
    ];
    let menu = menus::context(&commands, &qconvoy_win::receive::CONTEXT, &states, &icons);
    let items = menu.items();
    assert_eq!(items.len(), 3);
    for (item, (_, state, _)) in items.iter().zip(&states) {
        assert_eq!(item.enabled, state.is_ok(), "{}", item.text);
        assert!(item.bitmap, "{}", item.text);
    }
}

fn the_staging_reset_tip_names_its_state() {
    let f = fixture("reset-tip");
    let (w, frame) = (&f.app.w, &f.app.frame);
    assert!(!w.staging_reset.enabled());
    assert_eq!(
        frame.tips.text(w.staging_reset),
        catalog::STAGING_RESET_DEFAULT
    );
    // The pointer over the disabled button reaches its own tip.
    let r = w.staging_reset.rect_in(frame.window);
    let at = frame
        .tips
        .text_at(r.x.saturating_add(r.w / 2), r.y.saturating_add(r.h / 2));
    assert_eq!(at.as_deref(), Some(catalog::STAGING_RESET_DEFAULT));
    let staging = f.dir.path().join("staging");
    std::fs::create_dir_all(&staging).unwrap();
    frame
        .shell
        .with("test-staging", |c| c.set_staging(Some(staging.clone())));
    assert!(pump_until(Duration::from_secs(2), || w
        .staging_reset
        .enabled()));
    assert_eq!(
        frame.tips.text(w.staging_reset),
        catalog::STAGING_RESET_HINT
    );
    // While receiving, the tip names why.
    w.bind.set_text("127.0.0.1");
    w.port.set_text(&free_port().to_string());
    let landing = f.dir.path().join("in");
    std::fs::create_dir_all(&landing).unwrap();
    let key = key_file(f.dir.path());
    frame.shell.with("test-fields", |c| {
        c.set_landing(Some(landing.clone()));
        c.set_key_file(Some(key.clone()));
    });
    assert!(pump_until(Duration::from_secs(5), || w.receive.enabled()));
    controls::click(w.receive);
    assert!(pump_until(Duration::from_secs(5), || w.stop.enabled()));
    assert!(!w.staging_reset.enabled());
    // A settings save after the start can hold the Busy reason a moment.
    let want = catalog::reason(Reason::Receiving);
    assert!(
        pump_until(Duration::from_secs(5), || frame.tips.text(w.staging_reset)
            == want),
        "{}",
        frame.tips.text(w.staging_reset)
    );
    let tip = want.to_string();
    let at = frame
        .tips
        .text_at(r.x.saturating_add(r.w / 2), r.y.saturating_add(r.h / 2));
    assert_eq!(at.as_deref(), Some(tip.as_str()));
    controls::click(w.stop);
    assert!(pump_until(Duration::from_secs(10), || w.receive.enabled()));
}

fn manage_profiles_disables_row_buttons_with_no_profile() {
    let f = fixture("manage-empty");
    let frame = &f.app.frame;
    f.app.run_command(CommandId::ManageProfiles);
    let open = || frame.dialogs.borrow().iter().copied().find(|d| d.exists());
    assert!(pump_until(Duration::from_secs(5), || open().is_some()));
    drain(frame);
    let d = open().unwrap();
    let children = d.children();
    for text in [
        catalog::MANAGE_RENAME,
        catalog::MANAGE_DELETE,
        catalog::MANAGE_EXPORT,
    ] {
        let b = children.iter().copied().find(|c| c.text() == text).unwrap();
        assert!(!b.enabled(), "{text} is enabled with no profile");
    }
    let import = children
        .iter()
        .copied()
        .find(|c| c.text() == catalog::MANAGE_IMPORT)
        .unwrap();
    assert!(import.enabled());
    d.close();
}

fn name_of(c: Control) -> &'static str {
    labels::label(c).name
}

fn browse_buttons_and_tables_carry_their_names() {
    let r = fixture("names-receive");
    let w = &r.app.w;
    for (b, c) in [
        (w.browse_landing, ReceiveControl::BrowseLanding),
        (w.browse_staging, ReceiveControl::BrowseStaging),
        (w.browse_key, ReceiveControl::BrowseKey),
    ] {
        assert_eq!(
            theme::accessible_name(b).as_deref(),
            Some(name_of(Control::Receive(c)))
        );
    }
    assert_eq!(
        theme::accessible_name(w.table).as_deref(),
        Some(name_of(Control::Part(Part::ReceivedLog)))
    );
    drop(r);
    let s = send_fixture("names-send");
    assert_eq!(
        theme::accessible_name(s.app.w.browse).as_deref(),
        Some(name_of(Control::Send(SendControl::BrowseKey)))
    );
    assert_eq!(
        theme::accessible_name(s.app.w.table).as_deref(),
        Some(name_of(Control::Part(Part::SendTable)))
    );
}

fn the_fingerprint_is_a_tab_stop() {
    let f = fixture("fingerprint-tab");
    let frame = &f.app.frame;
    let fp: Hwnd = frame.fingerprint;
    assert!(controls::is_edit(fp) && controls::read_only(fp));
    const WS_TABSTOP: u32 = 0x0001_0000;
    assert!(fp.style() & WS_TABSTOP != 0);
    // Tab reaches it from the field before it in reading order.
    let next = window::next_tab_stop(frame.window, f.app.w.browse_key);
    let mut at = next;
    for _ in 0..4 {
        if at == fp {
            break;
        }
        at = window::next_tab_stop(frame.window, at);
    }
    assert_eq!(at, fp, "Tab from Browse does not reach the fingerprint");
}

/// The mnemonics of a window's buttons and check boxes against its menu
/// bar's and each other's: a button that shares one with a menu takes Alt
/// and the letter from it.
fn button_mnemonics_clear_of_the_bar(window: Hwnd, what: &str) {
    let bar: Vec<char> = Menu::of(window)
        .unwrap()
        .items()
        .iter()
        .filter_map(|i| keymap::mnemonic(&i.text))
        .collect();
    assert_eq!(bar.len(), 4, "{bar:?}");
    let buttons = button_mnemonics(window);
    assert!(!buttons.is_empty());
    assert_unique_mnemonics(window, what);
    for (text, m) in buttons {
        assert!(
            !bar.contains(&m),
            "button {text} shares {m} with the menu bar"
        );
    }
}

fn no_button_mnemonic_matches_a_menu_bar_mnemonic() {
    let f = fixture("mnemonics");
    button_mnemonics_clear_of_the_bar(f.app.frame.window, "Receive");
    let s = send_fixture("send-mnemonics");
    button_mnemonics_clear_of_the_bar(s.app.frame.window, "Send");
}
