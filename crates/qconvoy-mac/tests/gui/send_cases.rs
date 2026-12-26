//! Display cases of `qconvoy-send`.

use std::net::{Ipv4Addr, TcpListener};
use std::time::Duration;

use objc2_app_kit::{NSLevelIndicatorCell, NSResponder, NSView};
use qconvoy_app::catalog;
use qconvoy_app::connection::Connection;
use qconvoy_app::enablement::Reason;
use qconvoy_app::keymap::{self, CommandId, KeyForm, Program, Scope};
use qconvoy_app::labels::{self, Control};
use qconvoy_app::send::{RowView, SendControl};
use qconvoy_app::view::SendView;
use qconvoy_mac::send::{CONTEXT, PROGRESS};
use qconvoy_mac::sys::{self, Dropped, KeyPress};
use qconvoy_mac::{menus, table};

use super::harness::*;
use super::plumbing_cases::is_preferences;

fn reason_tip(control: SendControl, reason: Reason) -> String {
    labels::tooltip(
        Program::Send,
        Control::Send(control),
        KeyForm::Mac,
        Err(reason),
    )
}

fn names(want: &[&str]) -> Vec<String> {
    want.iter().map(|n| n.to_string()).collect()
}

fn press(key: char, command: bool, option: bool, shift: bool) -> KeyPress {
    KeyPress {
        key,
        shift,
        command,
        option,
        control: false,
    }
}

/// Points the controller at `port` on loopback with the test key, written
/// on the first call.
fn connect_to(f: &SendFixture, port: u16) {
    let key = f.dir.path().join("test.key");
    if !key.exists() {
        key_file(f.dir.path());
    }
    f.app.frame.shell.with("test-fields", |c| {
        c.set_host("127.0.0.1");
        c.set_port(&port.to_string());
        c.set_key_file(Some(key.clone()));
    });
}

/// The cell drawing row `row`'s progress, when it is a bar.
#[allow(deprecated, reason = "the Send table is cell-based")]
fn progress_cell(t: &sys::Table, row: isize) -> Option<objc2::rc::Retained<NSLevelIndicatorCell>> {
    t.preparedCellAtColumn_row(isize::try_from(PROGRESS).ok()?, row)
        .and_then(|c| c.downcast::<NSLevelIndicatorCell>().ok())
}

pub fn send_fields_and_enablement_render_from_the_controller() {
    let f = send_fixture("send-enable");
    let w = &f.app.w;
    assert!(!w.send.isEnabled());
    assert_eq!(
        tooltip(&w.send),
        reason_tip(SendControl::Send, Reason::NoHost)
    );
    // An edit of the host reaches the controller through the delegate.
    assert!(sys::type_text(&f.app.frame.window, &w.host, "127.0.0.1"));
    let no_key = reason_tip(SendControl::Send, Reason::NoKey);
    wait_for(|| equals(tooltip(&w.send), no_key.clone(), "Send's tooltip"));
    assert!(w.add_files.isEnabled() && !w.cancel.isEnabled());
    assert_eq!(tooltip(&w.add_files), "Add files to send (Cmd+O)");
    // The Sessions drop-down sets the controller's sessions.
    w.sessions.selectItemAtIndex(3);
    sys::fire(&w.sessions);
    drain();
    assert_eq!(w.sessions.indexOfSelectedItem(), 3);
    // A key file dropped on the key field is read on a worker.
    let key = key_file(f.dir.path());
    assert!(w.key.drop_file(key.clone()));
    assert!(pump_until(Duration::from_secs(5), || !text(
        &f.app.frame.fingerprint
    )
    .is_empty()));
    assert_eq!(text(&w.key), key.to_string_lossy());
    assert_eq!(
        tooltip(&w.send),
        reason_tip(SendControl::Send, Reason::NothingToSend)
    );
    // A row enables Send; selecting it fills Details.
    f.add_rows(&["a.txt"]);
    assert!(pump_until(Duration::from_secs(5), || w.send.isEnabled()));
    assert_eq!(text(&f.app.frame.status), catalog::added(1));
    table::select(&w.table, 0);
    wait_for(|| {
        let details = w.details.string().to_string();
        holds(
            details.starts_with("a.txt"),
            true,
            &format!("{details:?} from a.txt"),
        )
    });
    assert!(w.remove.isEnabled() && w.copy_details.isEnabled());
}

pub fn menus_cover_the_send_keymap() {
    let f = send_fixture("send-menus");
    for c in keymap::commands(Program::Send) {
        let item = f.app.frame.items.iter().find(|(id, _)| *id == c.id);
        assert!(item.is_some(), "{:?} has a menu item", c.id);
    }
    // Send has no preferences: the application menu holds no item for them.
    let bar = sys::app().mainMenu().unwrap();
    let app_menu = bar.itemAtIndex(0).unwrap().submenu().unwrap();
    let titles: Vec<String> = app_menu
        .itemArray()
        .iter()
        .map(|i| i.title().to_string())
        .collect();
    assert!(!titles.iter().any(|t| is_preferences(t)), "{titles:?}");
    // Each table-scope command runs from its macOS keys in the table.
    for c in keymap::commands(Program::Send)
        .iter()
        .filter(|c| c.scope == Scope::Table)
    {
        let keys = c.keys_for(KeyForm::Mac).unwrap();
        let (key, _) = menus::key_equivalent(keys);
        let k = press(
            key.chars().next().unwrap(),
            keys.primary,
            keys.alt,
            keys.shift,
        );
        assert_eq!(menus::table_command(Program::Send, k), Some(c.id));
    }
    assert_eq!(
        menus::table_command(Program::Send, press('\u{7f}', false, false, false)),
        Some(CommandId::RemoveSelected)
    );
    assert_eq!(
        menus::table_command(Program::Send, press('a', false, false, false)),
        None
    );
}

pub fn rows_move_drop_and_remove_through_the_controller() {
    let f = send_fixture("send-rows");
    let w = &f.app.w;
    f.add_rows(&["a.txt", "b.txt", "c.txt"]);
    // A keyboard move: Cmd+Option+Down in the table.
    table::select(&w.table, 0);
    drain();
    assert!(w.table.press(press('\u{F701}', true, true, false)));
    wait_for(|| equals(f.names(), names(&["b.txt", "a.txt", "c.txt"]), "the rows"));
    assert_eq!(text(&f.app.frame.status), catalog::moved_to(2, 3));
    assert_eq!(
        table::selected(&w.table),
        [1],
        "the moved row stays selected"
    );
    // A row drag dropped at the end.
    assert!(w.table.dropped(Dropped::Rows(vec![1]), 3));
    wait_for(|| equals(f.names(), names(&["b.txt", "c.txt", "a.txt"]), "the rows"));
    assert_eq!(table::selected(&w.table), [2]);
    // Files dropped from outside queue at the drop position.
    let d = f.dir.path().join("d.txt");
    std::fs::write(&d, b"d").unwrap();
    assert!(w.table.dropped(Dropped::Files(vec![d]), 1));
    assert!(pump_until(Duration::from_secs(5), || f.rows() == 4));
    assert_eq!(f.names(), ["b.txt", "d.txt", "c.txt", "a.txt"]);
    assert!(!w.table.dropped(Dropped::Rows(Vec::new()), 0));
    // The row menu and its keyboard point below the selected row.
    let menu = w.table.menu().unwrap();
    assert_eq!(
        usize::try_from(menu.numberOfItems()).unwrap(),
        CONTEXT.len()
    );
    table::select(&w.table, 1);
    drain();
    let at = table::menu_point(&w.table);
    let cell = w.table.frameOfCellAtColumn_row(0, 1);
    assert_eq!(at.y, cell.origin.y + cell.size.height + table::POPUP_RISE);
    // A sending row draws its progress as a bar.
    let row = RowView {
        name: "b.txt".into(),
        size: 10,
        status: "Sending".into(),
        progress: Some((5, 10)),
    };
    f.app
        .frame
        .shell
        .with("test-progress", |c| c.view_mut().set_row(0, &row));
    let bar = progress_cell(&w.table, 0).expect("a level indicator cell");
    assert!((bar.doubleValue() - 0.5).abs() < 1e-9);
    // Accessibility reads the row as its cells: the file, its state and the
    // bar with its value and range.
    let cells = w
        .table
        .accessibility_row(0)
        .expect("row 0 in the accessibility tree");
    let values: Vec<&str> = cells.iter().map(|c| c.value.as_str()).collect();
    assert!(
        values.contains(&"b.txt") && values.contains(&"Sending"),
        "{cells:?}"
    );
    let level = cells
        .iter()
        .find(|c| c.role == "AXLevelIndicator")
        .unwrap_or_else(|| panic!("no level indicator in {cells:?}"));
    assert_eq!(
        (level.value.as_str(), level.range),
        ("0.5", Some((0.0, 1.0)))
    );
    // Delete removes the selected rows.
    table::select(&w.table, 0);
    drain();
    assert!(w.table.press(press('\u{7f}', false, false, false)));
    assert!(pump_until(Duration::from_secs(5), || f.rows() == 3));
    assert_eq!(f.names(), ["d.txt", "c.txt", "a.txt"]);
}

pub fn the_text_tab_queues_its_text_as_a_row() {
    let f = send_fixture("send-text");
    let w = &f.app.w;
    w.tabs.selectTabViewItemAtIndex(1);
    drain();
    assert!(!w.queue_text.isEnabled());
    assert!(sys::type_text(&f.app.frame.window, &w.text, "hello"));
    wait_for(|| holds(w.queue_text.isEnabled(), true, "Queue Text enabled"));
    sys::fire(&w.queue_text);
    assert!(pump_until(Duration::from_secs(5), || f.rows() == 1));
    w.tabs.selectTabViewItemAtIndex(0);
}

/// True once AppKit shows a tooltip with the pointer at `v`'s center,
/// after it left `away` and the last tooltip closed.
fn tip_on_hover(v: &NSView, away: &NSView) -> bool {
    let b = away.bounds();
    sys::hover(
        away,
        objc2_foundation::NSPoint::new(b.size.width - 2.0, 2.0),
    );
    pump_until(Duration::from_secs(3), || !sys::tooltip_shown());
    let b = v.bounds();
    sys::hover(
        v,
        objc2_foundation::NSPoint::new(b.size.width / 2.0, b.size.height / 2.0),
    );
    pump_until(Duration::from_secs(5), sys::tooltip_shown)
}

/// On drop, parks the pointer off every window and pumps until no tooltip
/// shows, at most 3 s, so the next case does not hide a window under it.
/// Declared after the fixture, it drops first, on a panic too.
struct ParkPointer;

impl Drop for ParkPointer {
    fn drop(&mut self) {
        if !sys::park() {
            println!("gui: no point off every window to park the pointer");
        }
        pump_until(Duration::from_secs(3), || !sys::tooltip_shown());
    }
}

pub fn a_disabled_button_shows_its_reason_on_hover() {
    let f = send_fixture("disabled-tip");
    let _park = ParkPointer;
    let w = &f.app.w;
    #[allow(deprecated, reason = "the runners start at macOS 15; one call")]
    sys::app().activateIgnoringOtherApps(true);
    f.app.frame.window.makeKeyAndOrderFront(None);
    w.tabs.selectTabViewItemAtIndex(1);
    // A tooltip shows only in the key window; the Browse check below prints
    // and skips where none shows.
    let window = &f.app.frame.window;
    if !pump_until(WAIT, || window.isKeyWindow()) {
        println!("gui: the Send window did not become key within {WAIT:?}");
    }
    drain();
    let content = &f.app.frame.content;
    // The view under the pointer carries the disabled reason.
    assert!(!w.queue_text.isEnabled());
    let b = w.queue_text.bounds();
    let center = objc2_foundation::NSPoint::new(b.size.width / 2.0, b.size.height / 2.0);
    let hit = content
        .hitTest(w.queue_text.convertPoint_toView(center, None))
        .expect("a view under the pointer");
    assert_eq!(
        tooltip(&hit),
        reason_tip(SendControl::QueueText, Reason::NoText)
    );
    assert!(hit.downcast_ref::<objc2_app_kit::NSControl>().is_none());
    if !tip_on_hover(&w.browse, content) {
        println!("gui: no tooltip over the enabled Browse; the disabled tooltip is not checked");
        w.tabs.selectTabViewItemAtIndex(0);
        return;
    }
    assert!(
        tip_on_hover(&w.queue_text, content),
        "the disabled Queue Text shows its reason"
    );
    w.tabs.selectTabViewItemAtIndex(0);
}

pub fn the_indicator_follows_test_connection() {
    let f = send_fixture("send-indicator");
    let ind = &f.app.frame.indicator;
    assert_eq!(ind.state(), Some(Connection::Idle));
    assert_eq!(
        text(&ind.word),
        catalog::connection_word(Program::Send, Connection::Idle)
    );
    // A closed port fails the test: red until the next attempt.
    connect_to(&f, free_port());
    assert!(pump_until(Duration::from_secs(5), || f
        .app
        .w
        .test
        .isEnabled()));
    sys::fire(&f.app.w.test);
    assert!(pump_until(Duration::from_secs(10), || ind.state()
        == Some(Connection::Failed)));
    assert_eq!(
        tooltip(&ind.word),
        catalog::connection_hint(Program::Send, Connection::Failed)
    );
    // A listener that never answers holds the test at Connecting until
    // Cancel, which returns to Not connected.
    let silent = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    connect_to(&f, silent.local_addr().unwrap().port());
    assert!(pump_until(Duration::from_secs(5), || f
        .app
        .w
        .test
        .isEnabled()));
    sys::fire(&f.app.w.test);
    assert!(pump_until(Duration::from_secs(5), || ind.state()
        == Some(Connection::Pending)));
    sys::fire(&f.app.w.cancel);
    assert!(pump_until(Duration::from_secs(10), || ind.state()
        == Some(Connection::Idle)));
    drop(silent);
}

pub fn send_and_cancel_hand_the_focus_to_each_other() {
    let f = send_fixture("send-focus");
    let w = &f.app.w;
    let window = &f.app.frame.window;
    // A listener that never answers holds the send until Cancel.
    let silent = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    connect_to(&f, silent.local_addr().unwrap().port());
    f.add_rows(&["one.txt"]);
    assert!(pump_until(Duration::from_secs(5), || w.send.isEnabled()));
    if !window.makeFirstResponder(Some(&**w.send as &NSResponder)) {
        println!("gui: Send takes no focus (Full Keyboard Access off); the handoff is not checked");
        return;
    }
    let on = |v: &NSView| sys::first_responder(window).is_some_and(|r| &*r == v);
    sys::fire(&w.send);
    assert!(pump_until(Duration::from_secs(5), || w.cancel.isEnabled()));
    assert!(on(&w.cancel), "Cancel takes the focus from Send");
    // The canceled row stays sendable: Send takes the focus back and
    // resends the row.
    sys::fire(&w.cancel);
    assert!(pump_until(Duration::from_secs(10), || !w
        .cancel
        .isEnabled()));
    let holder = || {
        sys::first_responder(window)
            .map(|r| format!("{:?}", r.class()))
            .unwrap_or_default()
    };
    assert!(
        pump_until(Duration::from_secs(5), || on(&w.send)),
        "Send takes the focus back; it is on {}",
        holder()
    );
    sys::fire(&w.send);
    assert!(pump_until(Duration::from_secs(5), || w.cancel.isEnabled()));
    assert!(on(&w.cancel), "Cancel takes the focus from the resend");
    sys::fire(&w.cancel);
    assert!(pump_until(Duration::from_secs(10), || !w
        .cancel
        .isEnabled()));
    drop(silent);
}
