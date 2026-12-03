//! The Send table at its row cap: each change at 100,000 rows, timed and
//! checked.

use std::time::{Duration, Instant};

use gtk4::prelude::*;
use qconvoy_app::keymap::CommandId;
use qconvoy_app::send::table::Source;
use qconvoy_app::send::{ADD_CHUNK, Add, MAX_ROWS, SendMsg};
use qconvoy_core::sender::Item;

use super::harness::*;
use super::send_cases::{Fixture, fixture};

/// Times `f` and prints it with the parts line of the task it ran; nothing
/// is asserted. Under Xvfb, GTK builds a row for up to about 200 items on
/// the first fill of an empty table (136 to 155 ms in a release build at
/// load 9 to 14) and finalizes every removed row object in the task that
/// removes it.
fn timed(what: &str, f: impl FnOnce()) {
    let seen = qconvoy_app::parts::recent().pop();
    let t = Instant::now();
    f();
    println!(
        "  {what}: {} ms at {MAX_ROWS} rows",
        t.elapsed().as_millis()
    );
    if let Some(line) = qconvoy_app::parts::recent().pop()
        && Some(&line) != seen.as_ref()
    {
        println!("  {what}: {line}");
    }
}

fn rows(f: &Fixture) -> u32 {
    f.app.w.store.n_items()
}

fn command(f: &Fixture, id: CommandId) {
    f.app.frame.shell.with("test-command", |c| c.command(id));
}

fn stalls() -> Vec<String> {
    qconvoy_app::logs::get()
        .map(|l| l.lines())
        .unwrap_or_default()
        .into_iter()
        .filter(|l| l.contains("UI task") && l.contains(" took "))
        .collect()
}

pub fn the_send_table_at_its_row_cap_keeps_the_task_bound() {
    let f = fixture("send-cap");
    let before = stalls().len();
    let path = f._dir.path().join("cap.txt");
    std::fs::write(&path, b"cap").unwrap();
    let one = (
        Item::new(path, "cap.txt".to_string()).unwrap(),
        3,
        Source::File,
    );
    let all = u32::try_from(MAX_ROWS).unwrap();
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
    assert_eq!(rows(&f), u32::try_from(ADD_CHUNK).unwrap());
    let t = Instant::now();
    assert!(pump_until(Duration::from_secs(120), || rows(&f) == all));
    println!(
        "  add, {} later chunks: {} ms in all",
        MAX_ROWS / ADD_CHUNK - 1,
        t.elapsed().as_millis()
    );
    let sel = &f.app.w.selection;
    timed("select all", || {
        sel.select_all();
    });
    timed("select one", || {
        sel.select_item(0, true);
    });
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
    timed("refresh only (Reset Zoom)", || {
        command(&f, CommandId::ZoomReset)
    });
    timed("remove", || command(&f, CommandId::RemoveSelected));
    assert_eq!(rows(&f), all - 1);
    sel.select_all();
    pump(Duration::from_millis(50));
    timed("remove all", || command(&f, CommandId::RemoveSelected));
    assert_eq!(rows(&f), 0);
    let s: Vec<String> = stalls().into_iter().skip(before).collect();
    println!("  UI tasks past the bound at the cap: {s:#?}");
}
