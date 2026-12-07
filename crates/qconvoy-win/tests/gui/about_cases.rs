//! The About open, timed by part, and the Licenses open. Runs first, so the
//! parts that pay a one-time cost in the process pay it here.

use std::time::{Duration, Instant};

use qconvoy_app::about::{self, About};
use qconvoy_app::catalog;
use qconvoy_app::keymap::{self, Program};
use qconvoy_app::prefs::Channel;
use qconvoy_app::view::UpdateAsk;
use qconvoy_core::settings::{Mode, Settings};
use qconvoy_win::form::Dialog;
use qconvoy_win::icons;
use qconvoy_win::sys::controls::Kind;

use super::harness::*;

pub const CASES: [(&str, fn()); 3] = [
    (
        "about_opens_inside_the_task_bound",
        about_opens_inside_the_task_bound,
    ),
    (
        "licenses_open_inside_the_task_bound",
        licenses_open_inside_the_task_bound,
    ),
    (
        "a_destroyed_update_dialog_clears_its_handle",
        a_destroyed_update_dialog_clears_its_handle,
    ),
];

fn timed<T>(what: &str, f: impl FnOnce() -> T) -> T {
    let t = Instant::now();
    let out = f();
    println!("  {what}: {} ms", t.elapsed().as_millis());
    out
}

fn about_opens_inside_the_task_bound() {
    let f = fixture("about-parts");
    let frame = &f.app.frame;
    let settings = Settings {
        mode: Mode::Explicit,
        dir: f.dir.path().join("settings"),
        install_dir: f.dir.path().to_path_buf(),
    };
    let model = About::new(Program::Receive, &settings, &qconvoy_win::frame::runtime());
    for run in ["first", "second"] {
        let side = 64;
        timed(&format!("{run}: light program icon at {side} px"), || {
            icons::app_icon(Program::Receive, true, side)
        });
        let d = timed(&format!("{run}: dialog"), || {
            Dialog::new(frame.window, "About", false, frame.look())
        });
        timed(&format!("{run}: link, memo, buttons"), || {
            d.add(Kind::Link, 100, "<a>link</a>");
            d.add(Kind::Memo, 101, "facts");
            d.add(Kind::Button, 102, "Close");
        });
        d.hwnd.close();
        pump(Duration::from_millis(20));
        let before = stalls().len();
        timed(&format!("{run}: About"), || {
            let _parts = qconvoy_app::parts::begin("about-case");
            qconvoy_win::about::about(frame, &model);
        });
        let opened: Vec<_> = frame
            .dialogs
            .borrow()
            .iter()
            .copied()
            .filter(|d| d.exists())
            .collect();
        assert!(!opened.is_empty(), "About opened");
        for d in opened {
            d.close();
        }
        pump(Duration::from_millis(20));
        let s: Vec<String> = stalls().into_iter().skip(before).collect();
        println!("  {run}: UI tasks past the bound: {s:#?}");
    }
}

/// The longest single loop pump over `d`.
fn slowest_turn(d: Duration) -> Duration {
    let start = Instant::now();
    let mut slowest = Duration::ZERO;
    while start.elapsed() < d {
        let t = Instant::now();
        qconvoy_win::sys::window::pump(qconvoy_win::sys::Hwnd::NONE, None);
        slowest = slowest.max(t.elapsed());
        std::thread::sleep(Duration::from_millis(2));
    }
    slowest
}

/// The open and the loop turns after it, with the full third-party text; the
/// bound is asserted in a release build.
fn licenses_open_inside_the_task_bound() {
    let f = fixture("licenses");
    let frame = &f.app.frame;
    let title = keymap::display(catalog::LICENSES);
    for run in ["first", "second"] {
        let t = Instant::now();
        let w =
            qconvoy_win::dialogs::open_text(frame.window, frame.look(), &title, &about::licenses());
        let open = t.elapsed();
        let turn = slowest_turn(Duration::from_millis(400));
        println!("  {run}: Licenses open {open:?}, longest turn after it {turn:?}");
        if !cfg!(debug_assertions) {
            let took = open.max(turn);
            assert!(took < Duration::from_millis(100), "Licenses took {took:?}");
        }
        w.close();
        pump(Duration::from_millis(20));
    }
}

/// `Request::CloseUpdate` posts `WM_CLOSE` to the stored handle, so the
/// handle must name the open dialog only: a destroyed dialog clears it, and
/// an older dialog's destroy leaves a newer one's in place.
fn a_destroyed_update_dialog_clears_its_handle() {
    let f = fixture("update-handle");
    let frame = &f.app.frame;
    let ask = UpdateAsk {
        found: Err("held by the test".into()),
        managed: None,
        at_startup: false,
        channel: Channel::Testing,
    };
    qconvoy_win::about::update(frame, &ask, Box::new(|_| {}));
    let older = frame.update_dialog.get();
    assert!(older.exists(), "the first update dialog opened");
    qconvoy_win::about::update(frame, &ask, Box::new(|_| {}));
    let newer = frame.update_dialog.get();
    assert!(
        newer.exists() && newer != older,
        "the second update dialog opened"
    );
    older.close();
    pump(Duration::from_millis(20));
    assert!(!older.exists());
    assert_eq!(
        frame.update_dialog.get(),
        newer,
        "the older destroy keeps the newer handle"
    );
    newer.close();
    pump(Duration::from_millis(20));
    assert!(!newer.exists());
    assert!(
        frame.update_dialog.get().is_none(),
        "the destroy clears the handle"
    );
}
