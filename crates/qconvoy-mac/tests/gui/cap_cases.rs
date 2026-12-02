//! The Send table at its row cap: each change at 100,000 rows, timed, and
//! held to the UI task bound in a release build.

use std::time::{Duration, Instant};

use qconvoy_app::keymap::CommandId;
use qconvoy_app::send::table::Source;
use qconvoy_app::send::{ADD_CHUNK, Add, MAX_ROWS, SendMsg};
use qconvoy_core::sender::Item;
use qconvoy_mac::sys;

use super::harness::*;

/// Runs `f`, prints its time, past the task bound the parts of the task
/// it ran, and in a release build fails past the bound.
fn timed(what: &str, f: impl FnOnce()) {
    let t = Instant::now();
    f();
    let took = t.elapsed();
    println!("gui: {what}: {took:?} at {MAX_ROWS} rows");
    if took >= TASK_BOUND
        && let Some(line) = qconvoy_app::parts::recent().last()
    {
        println!("gui: {what}: {line}");
    }
    if !cfg!(debug_assertions) {
        assert!(took < TASK_BOUND, "{what} took {took:?}");
    }
}

/// Times a selection change in two parts: AppKit's own change of the
/// table's selection, printed only (124 ms for 100,000 rows on the
/// macos-15-intel runner, measured), then the window's task, the selection
/// read and the controller's `select`, held to the bound as [`timed`].
fn selection(f: &SendFixture, what: &str, change: impl FnOnce()) {
    let table = &f.app.w.table;
    let mut hook = None;
    table.hooks(|h| hook = h.selected.take());
    let t = Instant::now();
    change();
    println!("gui: {what}, AppKit's part: {:?}", t.elapsed());
    table.hooks(|h| h.selected = hook);
    timed(&format!("{what}, the window's task"), || {
        let rows = f.app.w.selected();
        f.app.frame.shell.with("select-rows", |c| c.select(&rows));
    });
}

/// Prints the newest parts line of `task`.
fn print_parts(what: &str, task: &str) {
    let prefix = format!("parts of {task}:");
    if let Some(line) = qconvoy_app::parts::recent()
        .iter()
        .rev()
        .find(|l| l.starts_with(&prefix))
    {
        println!("gui: {what}: {line}");
    }
}

fn command(f: &SendFixture, id: CommandId) {
    f.app.frame.shell.with("test-command", |c| c.command(id));
}

pub fn the_send_table_at_its_row_cap_keeps_the_task_bound() {
    let f = send_fixture("send-cap");
    let path = f.dir.path().join("cap.txt");
    std::fs::write(&path, b"cap").unwrap();
    let one = (
        Item::new(path, "cap.txt".to_string()).unwrap(),
        3,
        Source::File,
    );
    let rows_in: Vec<_> = (0..MAX_ROWS).map(|_| one.clone()).collect();
    timed("add, first chunk", || {
        f.app.frame.shell.with("test-add", |c| {
            c.handle(SendMsg::Added(Add {
                seq: None,
                at: None,
                rows: rows_in,
                errors: Vec::new(),
                done: 0,
            }))
        });
    });
    print_parts("add, first chunk", "test-add");
    assert_eq!(f.rows(), ADD_CHUNK);
    let t = Instant::now();
    assert!(pump_until(Duration::from_secs(120), || f.rows() == MAX_ROWS));
    println!(
        "gui: add, {} later chunks: {:?} in all, longest turn after {:?}",
        MAX_ROWS / ADD_CHUNK - 1,
        t.elapsed(),
        slowest_turn(Duration::from_millis(200))
    );
    let table = &f.app.w.table;
    selection(&f, "select all", || sys::select_all(table));
    selection(&f, "select one", || qconvoy_mac::table::select(table, 0));
    pump(Duration::from_millis(50));
    timed("move to bottom", || command(&f, CommandId::MoveToBottom));
    assert_eq!(f.app.w.selected(), [MAX_ROWS - 1]);
    timed("move to top", || command(&f, CommandId::MoveToTop));
    timed("move down", || command(&f, CommandId::MoveDown));
    timed("drag to the end", || {
        f.app
            .frame
            .shell
            .with("test-drag", |c| c.drag(&[1], MAX_ROWS));
    });
    assert_eq!(f.app.w.selected(), [MAX_ROWS - 1]);
    timed("theme dark", || command(&f, CommandId::ThemeDark));
    timed("theme light", || command(&f, CommandId::ThemeLight));
    timed("remove", || command(&f, CommandId::RemoveSelected));
    assert_eq!(f.rows(), MAX_ROWS - 1);
    sys::select_all(table);
    pump(Duration::from_millis(50));
    timed("remove all", || command(&f, CommandId::RemoveSelected));
    print_parts("remove all", "test-command");
    assert_eq!(f.rows(), 0);
    command(&f, CommandId::ThemeSystem);
}
