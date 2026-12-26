//! The Win32 Send table at its row cap: each change at 100,000 rows, timed,
//! and Add Folder of 100,000 files with the loop's answer time measured.
//! `scripts/slow-tests.sh` runs both in a release build on Windows.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use qconvoy_app::keymap::CommandId;
use qconvoy_app::send::{ADD_FIRST, Add, MAX_ROWS, SendMsg};
use qconvoy_app::watchdog::BUDGET;
use qconvoy_app::watchdog::record::{self, Kind, Mark};
use qconvoy_core::workers::Workers;
use qconvoy_win::sys::{controls, rows, theme};

use super::harness::*;

pub const CASES: [(&str, fn()); 2] = [
    (
        "the_send_table_at_its_row_cap_keeps_the_task_bound",
        the_send_table_at_its_row_cap_keeps_the_task_bound,
    ),
    (
        "add_folder_at_the_row_cap_keeps_the_loop_answering",
        add_folder_at_the_row_cap_keeps_the_loop_answering,
    ),
];

/// Times `f` on the UI thread and prints it with the parts line of the task
/// it ran; the bound is asserted in a release build, since the debug build
/// of the workspace crates is not optimized.
fn timed(what: &str, f: impl FnOnce()) {
    let seen = qconvoy_app::parts::recent().pop();
    let t = Instant::now();
    f();
    let ms = t.elapsed().as_millis();
    println!("  {what}: {ms} ms at {MAX_ROWS} rows");
    if let Some(line) = qconvoy_app::parts::recent().pop()
        && Some(&line) != seen.as_ref()
    {
        println!("  {what}: {line}");
    }
    if !cfg!(debug_assertions) {
        assert!(ms < 100, "{what} took {ms} ms");
    }
}

fn the_send_table_at_its_row_cap_keeps_the_task_bound() {
    let f = send_fixture("send-cap");
    let (app, table) = (&f.app, f.app.w.table);
    let before = Mark::now();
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
    assert_eq!(rows::count(table), ADD_FIRST);
    let t = Instant::now();
    assert!(pump_until(Duration::from_secs(60), || rows::count(table) == MAX_ROWS));
    println!("  add, later chunks: {} ms in all", t.elapsed().as_millis());
    timed("select all", || controls::select_all_rows(table));
    drain(&app.frame);
    timed("selection report", || {
        let sel = controls::selected_rows(table);
        app.frame.shell.with("test-select", |c| c.select(&sel));
    });
    controls::focus_row(table, 0);
    drain(&app.frame);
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
    timed("theme dark, later tasks", || drain(&app.frame));
    timed("theme light", || app.run_command(CommandId::ThemeLight));
    timed("theme light, later tasks", || drain(&app.frame));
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
    // A switch applies menu icons from the window's cache once the worker
    // has rendered both inks, so the parts below start from that cache.
    let cache = || app.frame.current.icons();
    assert!(
        pump_until(Duration::from_secs(30), || cache().render().is_none()),
        "the worker's icon render did not arrive"
    );
    let ui_renders = cache().ui_renders();
    let states = app.frame.states();
    for dark in [true, false] {
        timed(&format!("  menu icons dark {dark}"), || {
            let icons = cache().follow(dark, dark, win.dpi());
            qconvoy_win::menus::render(win, &app.frame.commands, &states, Some(&icons));
            qconvoy_win::menus::render(
                win,
                &app.frame.commands,
                &states,
                Some(&app.frame.current.icons()),
            );
        });
    }
    assert_eq!(
        cache().ui_renders(),
        ui_renders,
        "menu icons rendered on the UI thread"
    );
    controls::focus_row(table, MAX_ROWS - 1);
    drain(&app.frame);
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
    drain(&app.frame);
    timed("remove all", || app.run_command(CommandId::RemoveSelected));
    assert_eq!(rows::count(table), 0);
    let s = record::since(&before, Kind::Task);
    println!("  UI tasks past the bound at the cap: {s:#?}");
    if !cfg!(debug_assertions) {
        assert!(s.is_empty(), "{s:#?}");
    }
}

/// What the samplers saw while the UI thread ran.
#[derive(Default)]
struct Seen {
    /// The longest answer times, each with when it began.
    gaps: Vec<(Duration, Duration)>,
    /// Each UI task label and the longest it was seen open.
    tasks: BTreeMap<&'static str, Duration>,
}

/// Add Folder of [`MAX_ROWS`] files through the controller's add path, from
/// the chooser's answer on. One thread sends `WM_NULL` and times each
/// answer: the gap in which the UI thread reads no message. Another samples
/// the watchdog's breadcrumb every 2 ms for the longest each task ran.
fn add_folder_at_the_row_cap_keeps_the_loop_answering() {
    if cfg!(debug_assertions) {
        println!("  skipped: scripts/slow-tests.sh measures it in a release build");
        return;
    }
    let f = send_fixture("send-add-folder");
    let src = f.dir.path().join("many");
    std::fs::create_dir(&src).unwrap();
    let t = Instant::now();
    for i in 0..MAX_ROWS {
        std::fs::File::create(src.join(format!("f{i:06}.txt"))).unwrap();
    }
    println!(
        "  {MAX_ROWS} files written in {} ms",
        t.elapsed().as_millis()
    );
    let (app, table) = (&f.app, f.app.w.table);
    let before = Mark::now();
    let seen = Arc::new(Mutex::new(Seen::default()));
    let stop = Arc::new(AtomicBool::new(false));
    let start = Instant::now();
    let workers = Workers::new();
    let pinged = Arc::new(AtomicBool::new(false));
    {
        let (seen, stop, window) = (Arc::clone(&seen), Arc::clone(&stop), app.frame.window);
        let pinged = Arc::clone(&pinged);
        workers
            .spawn("test-pinger", move |_| {
                while !stop.load(Ordering::Acquire) {
                    let at = start.elapsed();
                    let took = window
                        .answer_time(Duration::from_secs(30))
                        .unwrap_or(Duration::from_secs(30));
                    let mut s = seen.lock().unwrap();
                    s.gaps.push((took, at));
                    s.gaps.sort_by(|a, b| b.cmp(a));
                    s.gaps.truncate(5);
                    drop(s);
                    std::thread::sleep(Duration::from_millis(2));
                }
                pinged.store(true, Ordering::Release);
            })
            .unwrap();
    }
    {
        let (seen, stop, crumbs) = (
            Arc::clone(&seen),
            Arc::clone(&stop),
            app.frame.shell.crumbs(),
        );
        workers
            .spawn("test-sampler", move |_| {
                while !stop.load(Ordering::Acquire) {
                    for (label, open) in crumbs.trail().open {
                        let mut s = seen.lock().unwrap();
                        let max = s.tasks.entry(label).or_default();
                        *max = (*max).max(open);
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
            })
            .unwrap();
    }
    app.frame
        .shell
        .with("test-add-folder", |c| c.add_paths(vec![src.clone()], None));
    let done = pump_until(Duration::from_secs(300), || rows::count(table) == MAX_ROWS);
    let total = start.elapsed();
    // The pinger's last send is answered while the loop pumps.
    stop.store(true, Ordering::Release);
    wait_for(|| holds(pinged.load(Ordering::Acquire), true, "the pinger's end"));
    workers.close(Duration::from_secs(10)).unwrap();
    assert!(
        done,
        "{} rows after {} ms",
        rows::count(table),
        total.as_millis()
    );
    println!("  rows after {} ms", total.as_millis());
    let seen = seen.lock().unwrap();
    for (took, at) in &seen.gaps {
        println!(
            "  answer took {} ms at {} ms",
            took.as_millis(),
            at.as_millis()
        );
    }
    for (label, open) in &seen.tasks {
        println!("  task {label}: longest seen {} ms", open.as_millis());
    }
    let s = record::since(&before, Kind::Task);
    println!("  UI tasks past the bound: {s:#?}");
    assert!(s.is_empty(), "{s:#?}");
    let longest = seen.gaps.first().map_or(Duration::ZERO, |g| g.0);
    assert!(longest < BUDGET, "the loop answered after {longest:?}");
}
