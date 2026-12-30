//! Display cases of `qconvoy-receive`.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::time::{Duration, Instant};

use objc2_app_kit::{NSControlStateValueOn, NSResponder};
use objc2_foundation::NSString;
use qconvoy_app::catalog;
use qconvoy_app::connection::Connection;
use qconvoy_app::enablement::Reason;
use qconvoy_app::keymap::{CommandId, KeyForm, Program};
use qconvoy_app::labels::{self, Control};
use qconvoy_app::receive::{MAX_LOG, ReceiveControl, ReceiveMsg};
use qconvoy_app::view::ReceiveView;
use qconvoy_core::receiver::Received;
use qconvoy_core::records::LandedEntry;
use qconvoy_mac::sys::{self, KeyPress};
use qconvoy_mac::table;
use qconvoy_proto::id::MessageId;

use super::harness::*;
use super::plumbing_cases::button;

fn reason_tip(control: ReceiveControl, reason: Reason) -> String {
    labels::tooltip(
        Program::Receive,
        Control::Receive(control),
        KeyForm::Mac,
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

fn key(c: char, shift: bool) -> KeyPress {
    KeyPress {
        key: c,
        shift,
        command: false,
        option: false,
        control: false,
    }
}

pub fn receive_fields_and_enablement_render_from_the_controller() {
    let f = fixture("recv-enable");
    let w = &f.app.w;
    assert_eq!(text(&w.bind), "0.0.0.0");
    assert_eq!(text(&w.port), "7655");
    assert!(!w.receive.isEnabled());
    assert_eq!(
        tooltip(&w.receive),
        reason_tip(ReceiveControl::Receive, Reason::NoLanding)
    );
    assert!(!w.stop.isEnabled());
    // The staging field shows the default beside the landing folder.
    let landing = f.dir.path().join("in");
    f.app
        .frame
        .shell
        .with("test-landing", |c| c.set_landing(Some(landing.clone())));
    let want = catalog::staging_default(&landing.with_extension("staging").to_string_lossy());
    assert_eq!(qconvoy_mac::sys::placeholder::text(&w.staging), Some(want));
    assert_eq!(
        tooltip(&w.receive),
        reason_tip(ReceiveControl::Receive, Reason::NoKey)
    );
    // The clear button returns a chosen staging folder to the default.
    let staging = f.dir.path().join("stage");
    f.app
        .frame
        .shell
        .with("test-staging", |c| c.set_staging(Some(staging.clone())));
    assert_eq!(text(&w.staging), staging.to_string_lossy());
    assert!(w.staging_reset.isEnabled());
    sys::fire(&w.staging_reset);
    assert_eq!(text(&w.staging), "");
    assert!(!w.staging_reset.isEnabled());
    // An edit of the address reaches the controller through the delegate.
    assert!(sys::type_text(&f.app.frame.window, &w.bind, "x"));
    let no_address = reason_tip(ReceiveControl::Receive, Reason::NoAddress);
    wait_for(|| equals(tooltip(&w.receive), no_address.clone(), "Receive's tooltip"));
    w.bind.setStringValue(&NSString::from_str(""));
    assert!(sys::type_text(&f.app.frame.window, &w.bind, "127.0.0.1"));
    // A key file dropped on the key field is read on a worker; it fills the
    // fingerprint and enables Receive.
    let key = key_file(f.dir.path());
    assert!(w.key.drop_file(key.clone()));
    assert!(pump_until(Duration::from_secs(5), || w.receive.isEnabled()));
    assert!(!text(&f.app.frame.fingerprint).is_empty());
    assert_eq!(text(&w.key), key.to_string_lossy());
    assert_eq!(tooltip(&w.receive), "Start receiving (Cmd+R)");
    // Receive at Startup: the check box and the menu item share the state.
    assert_ne!(w.at_startup.state(), NSControlStateValueOn);
    sys::fire(&w.at_startup);
    let item = || {
        f.app
            .frame
            .items
            .iter()
            .find(|(id, _)| *id == CommandId::ReceiveAtStartup)
            .map(|(_, i)| i.state())
    };
    wait_for(|| {
        equals(
            (w.at_startup.state(), item()),
            (NSControlStateValueOn, Some(NSControlStateValueOn)),
            "the check box and menu item states",
        )
    });
}

pub fn the_received_log_keeps_its_cap_and_its_menu() {
    let f = fixture("recv-log");
    let started = Instant::now();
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
    assert_eq!(usize::try_from(w.table.numberOfRows()).unwrap(), MAX_LOG);
    {
        let rows = w.rows.borrow();
        let first = rows.front().unwrap();
        assert_eq!(first.cells[1], "file-1.txt");
        assert_eq!(first.cells[0].len(), 19, "local date and time");
        assert_eq!(first.cells[3], "127.0.0.1:40000");
    }
    assert_eq!(
        text(&f.app.frame.status),
        format!("Received file-{MAX_LOG}.txt")
    );
    // One selected row enables Show in Folder and Copy Path.
    assert!(!w.copy_path.isEnabled());
    table::select(&w.table, 0);
    wait_for(|| {
        holds(
            w.copy_path.isEnabled() && w.show_in_folder.isEnabled(),
            true,
            "Copy Path and Show in Folder enabled",
        )
    });
    // Shift+F10 and the Menu key open the row menu below the row.
    assert!(table::opens_menu(key('\u{F70D}', true)));
    assert!(table::opens_menu(key('\u{F735}', false)));
    assert!(!table::opens_menu(key('\u{F70D}', false)));
    let at = table::menu_point(&w.table);
    let cell = w.table.frameOfCellAtColumn_row(0, 0);
    assert_eq!(at.x, cell.origin.x);
    assert_eq!(at.y, cell.origin.y + cell.size.height + table::POPUP_RISE);
    // Select All of a full log reaches the controller. The send, with the
    // window's selection callback in it, is held to the task bound in a
    // release build; AppKit's redraw in the turns after it is printed only.
    assert!(
        f.app
            .frame
            .window
            .makeFirstResponder(Some(&**w.table as &NSResponder))
    );
    let t = Instant::now();
    sys::send_action(&f.app.frame.window, "selectAll:");
    let took = t.elapsed();
    println!("gui: Select All of {MAX_LOG} rows: {took:?}");
    println!(
        "gui: Select All of {MAX_LOG} rows, AppKit's redraw, longest turn: {:?}",
        slowest_turn(Duration::from_millis(400))
    );
    if !cfg!(debug_assertions) {
        assert!(took < TASK_BOUND, "Select All took {took:?}");
    }
    assert!(w.remove.isEnabled() && !w.copy_path.isEnabled());
    // Delete removes the selected rows from the log; the files stay.
    table::select(&w.table, 1);
    drain();
    assert!(w.table.press(key('\u{7f}', false)));
    let left = isize::try_from(MAX_LOG - 1).unwrap();
    wait_for(|| equals(w.table.numberOfRows(), left, "the rows"));
    assert_eq!(w.rows.borrow()[1].cells[1], "file-3.txt");
}

pub fn the_receiver_runs_and_the_indicator_follows() {
    let f = fixture("recv-run");
    let w = &f.app.w;
    let ind = &f.app.frame.indicator;
    assert_eq!(ind.state(), Some(Connection::Idle));
    assert_eq!(
        text(&ind.word),
        catalog::connection_word(Program::Receive, Connection::Idle)
    );
    let key = key_file(f.dir.path());
    let landing = f.dir.path().join("in");
    std::fs::create_dir_all(&landing).unwrap();
    let port = free_port();
    f.app.frame.shell.with("test-fields", |c| {
        c.set_bind("127.0.0.1");
        c.set_port(&port.to_string());
        c.set_landing(Some(landing.clone()));
        c.set_key_file(Some(key.clone()));
    });
    assert!(pump_until(Duration::from_secs(5), || w.receive.isEnabled()));
    sys::fire(&w.receive);
    assert!(pump_until(Duration::from_secs(5), || ind.state()
        == Some(Connection::Up)));
    assert!(w.stop.isEnabled() && !w.bind.isEnabled() && !w.landing.isEnabled());
    assert_eq!(
        tooltip(&ind.word),
        catalog::connection_hint(Program::Receive, Connection::Up)
    );
    for (id, dark) in [(CommandId::ThemeDark, true), (CommandId::ThemeLight, false)] {
        (f.app.frame.run)(id);
        // The read-back passes through a color space conversion (measured
        // 0x4ac163 for 0x3fb950 on macos-15), so the pixel is matched to the
        // nearer of the two theme colors.
        wait_for(|| {
            let rgb = ind.dot.image().and_then(|i| sys::center_rgb(&i)).unwrap();
            let near = |c: u32| -> i64 {
                [16, 8, 0]
                    .iter()
                    .map(|s| (i64::from((rgb >> s) & 0xff) - i64::from((c >> s) & 0xff)).abs())
                    .sum()
            };
            holds(
                near(Connection::Up.rgb(dark)) < near(Connection::Up.rgb(!dark)),
                true,
                &format!("dot {rgb:06x} nearer the dark {dark} color"),
            )
        });
    }
    sys::fire(&w.stop);
    assert!(pump_until(Duration::from_secs(10), || ind.state()
        == Some(Connection::Idle)));
    (f.app.frame.run)(CommandId::ThemeSystem);
    f.app.frame.quit();
    assert_eq!(
        f.app.frame.shell.stop(),
        qconvoy_mac::lifecycle::Stop::Clean
    );
}

pub fn manage_profiles_renders_its_buttons_from_the_controller() {
    let f = fixture("recv-manage");
    (f.app.frame.run)(CommandId::ManageProfiles);
    let s = sheet(&f.app.frame.window).expect("Manage Profiles");
    assert_eq!(sheet_title(&s), catalog::MANAGE_TITLE);
    // No profile: Rename has no row, Import has room. The sheet renders the
    // controller's states from a later run-loop turn.
    assert!(pump_until(Duration::from_secs(2), || !button(
        &s,
        catalog::MANAGE_RENAME
    )
    .isEnabled()));
    assert!(button(&s, catalog::MANAGE_IMPORT).isEnabled());
    // Save As over the sheet's owner adds a row and enables Rename.
    f.app.frame.shell.with("test-save", |c| {
        c.command(CommandId::SaveProfileAs);
    });
    let ask = sheet(&s).expect("Save As opens over Manage Profiles");
    end_sheets(&s);
    drop(ask);
    end_sheets(&f.app.frame.window);
}

pub fn receive_and_stop_hand_the_focus_to_each_other() {
    let f = fixture("recv-focus");
    let w = &f.app.w;
    let key = key_file(f.dir.path());
    let landing = f.dir.path().join("in");
    std::fs::create_dir_all(&landing).unwrap();
    let port = free_port();
    f.app.frame.shell.with("test-fields", |c| {
        c.set_bind("127.0.0.1");
        c.set_port(&port.to_string());
        c.set_landing(Some(landing.clone()));
        c.set_key_file(Some(key.clone()));
    });
    assert!(pump_until(Duration::from_secs(5), || w.receive.isEnabled()));
    if !f
        .app
        .frame
        .window
        .makeFirstResponder(Some(&**w.receive as &NSResponder))
    {
        println!(
            "gui: Receive takes no focus (Full Keyboard Access off); the handoff is not checked"
        );
        return;
    }
    let on = |v: &objc2_app_kit::NSView| {
        sys::first_responder(&f.app.frame.window).is_some_and(|r| &*r == v)
    };
    sys::fire(&w.receive);
    assert!(pump_until(Duration::from_secs(5), || w.stop.isEnabled()));
    assert!(on(&w.stop), "Stop takes the focus from Receive");
    sys::fire(&w.stop);
    assert!(pump_until(Duration::from_secs(10), || w
        .receive
        .isEnabled()));
    wait_for(|| {
        let holder = sys::first_responder(&f.app.frame.window)
            .map(|r| format!("{:?}", r.class()))
            .unwrap_or_default();
        holds(
            on(&w.receive),
            true,
            &format!("the focus on Receive (on {holder})"),
        )
    });
    // A render carries only changed states: one that disables Stop while
    // Receive stays disabled, and so is not in it, still hands the focus
    // to Receive once a later render enables it (the start's busy count
    // falling after Stop was pressed orders the renders this way).
    sys::fire(&w.receive);
    assert!(pump_until(Duration::from_secs(5), || on(&w.stop)));
    f.app.frame.shell.with("test-stop-alone", |c| {
        c.view_mut()
            .set_controls(&[(ReceiveControl::Stop, Err(Reason::NotReceiving))]);
    });
    assert!(!on(&w.stop), "the focus leaves the disabled Stop");
    f.app.frame.shell.with("test-receive-alone", |c| {
        c.view_mut()
            .set_controls(&[(ReceiveControl::Receive, Ok(()))]);
    });
    assert!(on(&w.receive), "Receive takes the focus back");
}
