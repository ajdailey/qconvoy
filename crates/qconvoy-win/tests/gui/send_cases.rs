//! The Win32 cases of `qconvoy-send`.

use std::time::{Duration, Instant};

use qconvoy_app::catalog;
use qconvoy_app::enablement::Reason;
use qconvoy_app::keymap::{self, CommandId, Program};
use qconvoy_app::labels::{self, Control};
use qconvoy_app::send::{MAX_ROWS, SendControl, SendMsg};
use qconvoy_win::menus::Commands;
use qconvoy_win::send::{App, CONTEXT};
use qconvoy_win::shell::Stop;
use qconvoy_win::sys::menu::Menu;
use qconvoy_win::sys::{Hwnd, controls, droptarget, rows, theme};

use super::harness::*;

pub const CASES: [(&str, fn()); 10] = [
    (
        "send_menus_and_the_row_menu_cover_the_keymap",
        send_menus_and_the_row_menu_cover_the_keymap,
    ),
    (
        "the_send_view_renders_the_controller",
        the_send_view_renders_the_controller,
    ),
    (
        "a_busy_send_worker_shows_the_busy_cursor",
        a_busy_send_worker_shows_the_busy_cursor,
    ),
    (
        "moves_and_a_row_drag_reach_the_controller",
        moves_and_a_row_drag_reach_the_controller,
    ),
    (
        "a_drop_reaches_the_controller",
        a_drop_reaches_the_controller,
    ),
    ("the_text_tab_queues_a_row", the_text_tab_queues_a_row),
    (
        "a_file_sent_lands_in_the_receive_window",
        a_file_sent_lands_in_the_receive_window,
    ),
    (
        "the_send_quit_leaves_no_thread",
        the_send_quit_leaves_no_thread,
    ),
    (
        "no_send_task_passed_its_bound",
        no_send_task_passed_its_bound,
    ),
    (
        "the_send_table_at_its_row_cap_keeps_the_task_bound",
        the_send_table_at_its_row_cap_keeps_the_task_bound,
    ),
];

fn add(app: &App, dir: &std::path::Path, names: &[&str]) {
    app.frame.post(SendMsg::Added {
        seq: None,
        at: None,
        rows: send_rows(dir, names),
        errors: Vec::new(),
    });
}

fn state(app: &App, c: SendControl) -> bool {
    app.frame
        .shell
        .read(|ctl| ctl.control_state(c).is_ok())
        .unwrap()
}

/// The screen point at the left of the table, at the gap before row `at`.
fn gap_point(app: &App, at: usize) -> (i32, i32) {
    let t = app.w.table;
    t.to_screen(8, rows::line_y(t, at))
}

fn shown(hwnd: Hwnd) -> bool {
    hwnd.style() & 0x1000_0000 != 0
}

fn send_menus_and_the_row_menu_cover_the_keymap() {
    let f = send_fixture("send-menus");
    let commands = Commands::new(Program::Send);
    let bar = Menu::of(f.app.frame.window).unwrap();
    let mut ids = Vec::new();
    for pos in 0..4u32 {
        let sub = bar.sub(pos).unwrap();
        for i in sub.items() {
            if i.submenu {
                continue;
            }
            ids.push(i.id);
        }
        if let Some(theme) = (0..sub.items().len())
            .filter_map(|p| sub.sub(u32::try_from(p).unwrap()))
            .next()
        {
            ids.extend(theme.items().iter().map(|i| i.id));
        }
    }
    for c in keymap::commands(Program::Send) {
        let id = commands.menu_id(c.id).unwrap();
        assert!(ids.contains(&id), "{:?} has no menu item", c.id);
    }
    for c in CONTEXT {
        assert!(commands.menu_id(c).is_some(), "{c:?} is not a Send command");
    }
}

fn the_send_view_renders_the_controller() {
    let f = send_fixture("send-view");
    let (w, frame) = (&f.app.w, &f.app.frame);
    assert!(!w.send.enabled(), "Send needs a peer, a key and a row");
    let tip = frame.tips.text(w.send);
    assert!(
        [Reason::NoHost, Reason::NoKey, Reason::NothingQueued]
            .iter()
            .any(|r| tip == catalog::reason(*r)),
        "{tip}"
    );
    w.host.set_text("127.0.0.1");
    w.port.set_text("7999");
    let key = key_file(f.dir.path());
    frame
        .shell
        .with("test-key", |c| c.set_key_file(Some(key.clone())));
    assert!(pump_until(Duration::from_secs(5), || !frame
        .fingerprint
        .text()
        .is_empty()));
    assert_eq!(w.key.text(), key.to_string_lossy());
    frame.shell.with("test-sessions", |c| c.set_sessions(3));
    assert_eq!(controls::selected_item(w.sessions), Some(2));
    controls::select_item(w.sessions, 0);
    controls::notify_parent(frame.window, w.sessions, controls::COMBO_CHANGED);
    assert_eq!(controls::selected_item(w.sessions), Some(0));
    add(&f.app, f.dir.path(), &["a.txt"]);
    assert!(
        pump_until(Duration::from_secs(5), || w.send.enabled()),
        "{}",
        frame.tips.text(w.send)
    );
    assert_eq!(f.app.cell(0, 0).as_deref(), Some("a.txt"));
    assert_eq!(f.app.cell(0, 1).as_deref(), Some("5 B"));
    assert_eq!(f.app.cell(0, 2).as_deref(), Some("Queued"));
    assert_eq!(rows::count(w.table), 1);
    for (c, hwnd) in w.controls(frame) {
        assert_eq!(hwnd.enabled(), state(&f.app, c), "{c:?}");
    }
    // The controls without a button are menu and row-menu commands.
    let buttons: Vec<SendControl> = w.controls(frame).iter().map(|(c, _)| *c).collect();
    for c in SendControl::ALL {
        assert!(!labels::label(Control::Send(c)).name.is_empty());
        if !buttons.contains(&c) {
            assert!(labels::command(Control::Send(c)).is_some(), "{c:?}");
        }
    }
}

fn a_busy_send_worker_shows_the_busy_cursor() {
    let f = send_fixture("send-busy");
    let frame = &f.app.frame;
    f.app.run_command(CommandId::CheckForUpdates);
    assert!(pump_until(Duration::from_secs(2), || frame.busy_cursor()));
    assert!(
        !f.app.w.browse.enabled(),
        "busy-gated controls are disabled"
    );
    assert_eq!(
        frame.tips.text(f.app.w.browse),
        catalog::reason(Reason::Busy)
    );
    assert_eq!(f.app.w.cancel.enabled(), state(&f.app, SendControl::Cancel));
    f.fetch.release();
    assert!(pump_until(Duration::from_secs(5), || !frame.busy_cursor()));
    assert!(f.app.w.browse.enabled());
}

fn moves_and_a_row_drag_reach_the_controller() {
    let f = send_fixture("send-move");
    let (app, table) = (&f.app, f.app.w.table);
    add(app, f.dir.path(), &["a", "b", "c"]);
    assert!(pump_until(Duration::from_secs(5), || row_names(app).len() == 3));
    controls::focus_row(table, 2);
    assert!(pump_until(Duration::from_secs(2), || state(
        app,
        SendControl::MoveToTop
    )));
    app.run_command(CommandId::MoveToTop);
    assert_eq!(row_names(app), ["c", "a", "b"]);
    assert_eq!(app.frame.status.text(), catalog::moved_to(1, 3));
    assert_eq!(controls::selected_rows(table), [0]);
    // A drag of the first row, dropped below the last one.
    let (sx, sy) = gap_point(app, 3);
    let (mx, my) = app.frame.window.from_screen(sx, sy.saturating_sub(2));
    app.drag.begin(app, 0);
    assert!(app.drag.active());
    app.drag.moved(app, mx, my);
    assert_eq!(app.drag.line(), Some(3));
    app.drag.finish(app, mx, my);
    assert!(!app.drag.active() && app.drag.line().is_none());
    assert_eq!(row_names(app), ["a", "b", "c"]);
    // A canceled drag moves nothing.
    app.drag.begin(app, 0);
    app.drag.moved(app, mx, my);
    app.drag.cancel(app);
    assert_eq!(row_names(app), ["a", "b", "c"]);
    pump(Duration::from_millis(50));
}

fn a_drop_reaches_the_controller() {
    let f = send_fixture("send-drop");
    let (app, w) = (&f.app, &f.app.w);
    assert!(droptarget::registered(w.table) && droptarget::registered(w.key));
    add(app, f.dir.path(), &["a", "b"]);
    assert!(pump_until(Duration::from_secs(5), || row_names(app).len() == 2));
    let single = f.dir.path().join("d.txt");
    std::fs::write(&single, b"d").unwrap();
    let folder = f.dir.path().join("walk");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("e.txt"), b"e").unwrap();
    std::fs::write(folder.join("f.txt"), b"f").unwrap();
    let (sx, sy) = gap_point(app, 1);
    assert!(droptarget::simulate(w.table, &[single, folder], sx, sy));
    assert!(
        pump_until(Duration::from_secs(10), || row_names(app).len() == 5),
        "{:?} {}",
        row_names(app),
        app.frame.status.text()
    );
    let names = row_names(app);
    assert_eq!((names[0].as_str(), names[4].as_str()), ("a", "b"));
    for want in ["d.txt", "e.txt", "f.txt"] {
        assert!(names[1..4].iter().any(|n| n.ends_with(want)), "{names:?}");
    }
    assert!(app.drag.line().is_none(), "the drop line goes after a drop");
    let key = key_file(f.dir.path());
    let (kx, ky) = w.key.to_screen(4, 4);
    assert!(droptarget::simulate(
        w.key,
        std::slice::from_ref(&key),
        kx,
        ky
    ));
    assert!(pump_until(Duration::from_secs(5), || !app
        .frame
        .fingerprint
        .text()
        .is_empty()));
    assert_eq!(w.key.text(), key.to_string_lossy());
}

fn the_text_tab_queues_a_row() {
    let f = send_fixture("send-text");
    let (app, w) = (&f.app, &f.app.w);
    assert!(shown(w.table) && !shown(w.text));
    w.show_tab(1);
    assert_eq!(rows::selected_tab(w.tabs), 1);
    assert!(!shown(w.table) && shown(w.text) && shown(w.queue_text));
    assert!(!w.queue_text.enabled(), "no text to queue");
    w.text.set_text("hello");
    controls::notify_parent(app.frame.window, w.text, controls::EDIT_CHANGED);
    assert!(pump_until(Duration::from_secs(2), || w
        .queue_text
        .enabled()));
    controls::click(w.queue_text);
    assert!(
        pump_until(Duration::from_secs(5), || app.rows.borrow().len() == 1),
        "{}",
        app.frame.status.text()
    );
    assert_eq!(app.rows.borrow()[0].size, 5);
    assert_eq!(w.text.text(), "hello", "Queue Text keeps the text");
    w.show_tab(0);
    assert!(shown(w.table) && !shown(w.text));
}

fn a_file_sent_lands_in_the_receive_window() {
    let r = fixture("e2e-receive");
    let s = send_fixture("e2e-send");
    let key = key_file(r.dir.path());
    let landing = r.dir.path().join("in");
    std::fs::create_dir_all(&landing).unwrap();
    let port = free_port();
    r.app.w.bind.set_text("127.0.0.1");
    r.app.w.port.set_text(&port.to_string());
    r.app.frame.shell.with("test-fields", |c| {
        c.set_landing(Some(landing.clone()));
        c.set_key_file(Some(key.clone()));
    });
    assert!(pump_until(Duration::from_secs(5), || r
        .app
        .w
        .receive
        .enabled()));
    controls::click(r.app.w.receive);
    assert!(pump_until(Duration::from_secs(5), || r
        .app
        .w
        .stop
        .enabled()));
    s.app.w.host.set_text("127.0.0.1");
    s.app.w.port.set_text(&port.to_string());
    s.app
        .frame
        .shell
        .with("test-key", |c| c.set_key_file(Some(key.clone())));
    add(&s.app, s.dir.path(), &["hello.txt"]);
    assert!(
        pump_until(Duration::from_secs(5), || s.app.w.send.enabled()),
        "{}",
        s.app.frame.tips.text(s.app.w.send)
    );
    controls::click(s.app.w.send);
    assert!(
        pump_until(Duration::from_secs(30), || r.app.rows.borrow().len() == 1
            && s.app.cell(0, 2).is_some_and(|t| t.starts_with("Landed"))),
        "send {:?}, receive {}",
        s.app.cell(0, 2),
        r.app.frame.status.text()
    );
    assert_eq!(
        std::fs::read(landing.join("hello.txt")).unwrap(),
        b"hello.txt"
    );
    s.app.frame.window.close();
    r.app.frame.window.close();
    assert_eq!(s.app.frame.shell.stop(), Stop::Clean);
    assert_eq!(r.app.frame.shell.stop(), Stop::Clean);
}

fn the_send_quit_leaves_no_thread() {
    let f = send_fixture("send-quit");
    assert!(pump_until(Duration::from_secs(5), || worker_thread_names()
        .contains(&"watchdog".to_string())));
    // Test Connection to a listener that never answers keeps a worker
    // running into the quit.
    let silent = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = silent.local_addr().unwrap().port();
    let w = &f.app.w;
    w.host.set_text("127.0.0.1");
    w.port.set_text(&port.to_string());
    let key = key_file(f.dir.path());
    f.app
        .frame
        .shell
        .with("test-key", |c| c.set_key_file(Some(key.clone())));
    assert!(pump_until(Duration::from_secs(5), || w.test.enabled()));
    controls::click(w.test);
    assert!(pump_until(Duration::from_secs(5), || worker_thread_names()
        .iter()
        .any(|n| n.starts_with("test-conn"))));
    let started = Instant::now();
    f.app.run_command(CommandId::Quit);
    assert!(pump_until(Duration::from_secs(5), || !f
        .app
        .frame
        .window
        .exists()));
    assert_eq!(f.app.frame.shell.stop(), Stop::Clean);
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(
        pump_until(Duration::from_secs(5), || worker_thread_names().is_empty()),
        "{:?}",
        worker_thread_names()
    );
    assert!(
        !droptarget::registered(w.table),
        "the drop targets are revoked"
    );
    drop(silent);
}

fn no_send_task_passed_its_bound() {
    let s = stalls();
    assert!(s.is_empty(), "{s:#?}");
}

/// Times `f` on the UI thread; the bound is asserted in a release build,
/// since the debug build of the workspace crates is not optimized.
fn timed(what: &str, f: impl FnOnce()) {
    let t = Instant::now();
    f();
    let ms = t.elapsed().as_millis();
    println!("  {what}: {ms} ms at {MAX_ROWS} rows");
    if !cfg!(debug_assertions) {
        assert!(ms < 100, "{what} took {ms} ms");
    }
}

fn the_send_table_at_its_row_cap_keeps_the_task_bound() {
    let f = send_fixture("send-cap");
    let (app, table) = (&f.app, f.app.w.table);
    let one = send_rows(f.dir.path(), &["cap.txt"]).pop().unwrap();
    let rows_in: Vec<_> = (0..MAX_ROWS).map(|_| one.clone()).collect();
    timed("add", || {
        app.frame.shell.with("test-add", |c| {
            c.handle(SendMsg::Added {
                seq: None,
                at: None,
                rows: rows_in,
                errors: Vec::new(),
            })
        });
    });
    assert_eq!(rows::count(table), MAX_ROWS);
    timed("select all", || controls::select_all_rows(table));
    pump(Duration::from_millis(50));
    timed("selection report", || {
        let sel = controls::selected_rows(table);
        app.frame.shell.with("test-select", |c| c.select(&sel));
    });
    controls::focus_row(table, 0);
    pump(Duration::from_millis(50));
    timed("move to bottom", || {
        app.run_command(CommandId::MoveToBottom)
    });
    assert_eq!(controls::selected_rows(table), [MAX_ROWS - 1]);
    timed("cell text", || {
        for i in 0..64 {
            let _ = app.cell(i, 2);
        }
    });
    timed("theme dark", || app.run_command(CommandId::ThemeDark));
    timed("theme dark, later tasks", || pump(Duration::from_millis(5)));
    timed("theme light", || app.run_command(CommandId::ThemeLight));
    timed("theme light, later tasks", || {
        pump(Duration::from_millis(5))
    });
    // A command that changes nothing on screen: the controller's refresh of
    // every control and command at the cap.
    timed("refresh only (Reset Zoom)", || {
        app.run_command(CommandId::ZoomReset)
    });
    // Parts of a switch, to place its cost.
    let win = app.frame.window;
    timed("  apply dark", || qconvoy_win::theme::apply(win, true));
    timed("  apply light", || qconvoy_win::theme::apply(win, false));
    timed("  table theme dark", || {
        theme::set_control_theme(table, theme::ControlTheme::DarkExplorer)
    });
    timed("  table colors dark", || {
        controls::set_table_colors(table, Some((0x2b2b2b, 0xe6e6e6)))
    });
    timed("  table theme light", || {
        theme::set_control_theme(table, theme::ControlTheme::Light)
    });
    timed("  table colors light", || {
        controls::set_table_colors(table, None)
    });
    timed("  title dark", || theme::set_dark_title(win, true));
    timed("  title light", || theme::set_dark_title(win, false));
    timed("  menus follow dark", || {
        qconvoy_win::theme::menus_follow(true)
    });
    timed("  menus follow light", || {
        qconvoy_win::theme::menus_follow(false)
    });
    let states = app.frame.states();
    for dark in [true, false] {
        timed(&format!("  menu icons dark {dark}"), || {
            let icons = qconvoy_win::icons::Icons::new(dark, dark, win.dpi());
            qconvoy_win::menus::render(win, &app.frame.commands, &states, &icons);
            qconvoy_win::menus::render(
                win,
                &app.frame.commands,
                &states,
                &app.frame.current.icons(),
            );
        });
    }
    timed("remove", || app.run_command(CommandId::RemoveSelected));
    assert_eq!(rows::count(table), MAX_ROWS - 1);
}
