//! The Send table at its row cap: each change at 100,000 rows, timed and
//! checked; every task of the add and of Remove of every row held to the UI
//! task bound.

use std::time::{Duration, Instant};

use gtk4::prelude::*;
use qconvoy_app::keymap::CommandId;
use qconvoy_app::send::table::Source;
use qconvoy_app::send::{ADD_FIRST, Add, MAX_ROWS, SendMsg};
use qconvoy_core::sender::Item;

use super::harness::*;
use super::send_cases::{Fixture, fixture};

/// Times `f`, prints it with the parts line of the task it ran and returns
/// the time.
fn timed(what: &str, f: impl FnOnce()) -> Duration {
    let seen = qconvoy_app::parts::recent().pop();
    let t = Instant::now();
    f();
    let took = t.elapsed();
    println!("  {what}: {} ms at {MAX_ROWS} rows", took.as_millis());
    if let Some(line) = qconvoy_app::parts::recent().pop()
        && Some(&line) != seen.as_ref()
    {
        println!("  {what}: {line}");
    }
    took
}

/// The longest of the add's tasks recorded after the first `skip` parts
/// lines, and how many there were.
fn add_tasks(skip: usize) -> (usize, f64) {
    let totals: Vec<f64> = qconvoy_app::parts::recent()
        .into_iter()
        .skip(skip)
        .filter(|l| l.contains(" split "))
        .filter_map(|l| l.rsplit("total ").next()?.strip_suffix(" ms")?.parse().ok())
        .collect();
    (totals.len(), totals.into_iter().fold(0.0, f64::max))
}

fn rows(f: &Fixture) -> u32 {
    f.app.w.store().n_items()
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
    let lines = qconvoy_app::parts::recent().len();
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
    assert_eq!(rows(&f), u32::try_from(ADD_FIRST).unwrap());
    let t = Instant::now();
    assert!(pump_until(Duration::from_secs(120), || rows(&f) == all));
    let (tasks, longest) = add_tasks(lines);
    println!(
        "  add: {tasks} tasks, {} ms in all after the first, longest {longest} ms",
        t.elapsed().as_millis()
    );
    let past: Vec<String> = stalls().into_iter().skip(before).collect();
    assert!(
        longest < TASK_BOUND.as_secs_f64() * 1000.0 && past.is_empty(),
        "an add task took {longest} ms: {past:#?}"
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
    let from = stalls().len();
    let took = timed("remove all", || command(&f, CommandId::RemoveSelected));
    assert!(took < TASK_BOUND, "Remove of every row took {took:?}");
    assert_eq!(rows(&f), 0, "the table empties in the Remove task");
    assert!(pump_until(Duration::from_secs(10), || f.app.w.held() == 0));
    let release: Vec<f64> = qconvoy_app::parts::recent()
        .into_iter()
        .filter(|l| l.contains("of release-rows"))
        .filter_map(|l| l.rsplit("total ").next()?.strip_suffix(" ms")?.parse().ok())
        .collect();
    println!(
        "  release: {} tasks, longest {} ms",
        release.len(),
        release.into_iter().fold(0.0, f64::max)
    );
    let past: Vec<String> = stalls().into_iter().skip(from).collect();
    assert!(
        past.is_empty(),
        "a task of Remove of every row took past the bound: {past:#?}"
    );
    let s: Vec<String> = stalls().into_iter().skip(before).collect();
    println!("  UI tasks past the bound at the cap: {s:#?}");
}
