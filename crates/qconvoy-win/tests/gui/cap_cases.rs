//! The Win32 Send table at its row cap: each change at 100,000 rows, timed.
//! `scripts/slow-tests.sh` runs it in a release build on Windows.

use std::time::{Duration, Instant};

use qconvoy_app::keymap::CommandId;
use qconvoy_app::send::{ADD_CHUNK, Add, MAX_ROWS, SendMsg};
use qconvoy_win::sys::{controls, rows, theme};

use super::harness::*;

pub const CASES: [(&str, fn()); 1] = [(
    "the_send_table_at_its_row_cap_keeps_the_task_bound",
    the_send_table_at_its_row_cap_keeps_the_task_bound,
)];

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
    let before = stalls().len();
    let one = send_rows(f.dir.path(), &["cap.txt"]).pop().unwrap();
    let rows_in: Vec<_> = (0..MAX_ROWS).map(|_| one.clone()).collect();
    timed("add, first chunk", || {
        app.frame.shell.with("test-add", |c| {
            c.handle(SendMsg::Added(Add {
                seq: None,
                at: None,
                rows: rows_in,
                errors: Vec::new(),
                done: 0,
            }))
        });
    });
    assert_eq!(rows::count(table), ADD_CHUNK);
    let t = Instant::now();
    assert!(pump_until(Duration::from_secs(60), || rows::count(table) == MAX_ROWS));
    println!(
        "  add, {} later chunks: {} ms in all",
        MAX_ROWS / ADD_CHUNK - 1,
        t.elapsed().as_millis()
    );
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
    controls::focus_row(table, MAX_ROWS - 1);
    pump(Duration::from_millis(50));
    timed("move to top", || app.run_command(CommandId::MoveToTop));
    timed("move down", || app.run_command(CommandId::MoveDown));
    timed("drag to the end", || {
        app.frame
            .shell
            .with("test-drag", |c| c.drag(&[1], MAX_ROWS));
    });
    assert_eq!(controls::selected_rows(table), [MAX_ROWS - 1]);
    timed("remove", || app.run_command(CommandId::RemoveSelected));
    assert_eq!(rows::count(table), MAX_ROWS - 1);
    controls::select_all_rows(table);
    pump(Duration::from_millis(50));
    timed("remove all", || app.run_command(CommandId::RemoveSelected));
    assert_eq!(rows::count(table), 0);
    let s: Vec<String> = stalls().into_iter().skip(before).collect();
    println!("  UI tasks past the bound at the cap: {s:#?}");
    if !cfg!(debug_assertions) {
        assert!(s.is_empty(), "{s:#?}");
    }
}
