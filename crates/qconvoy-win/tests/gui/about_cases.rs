//! The About open, timed by part, and the Licenses open. Runs first, so the
//! parts that pay a one-time cost in the process pay it here.

use std::time::{Duration, Instant};

use qconvoy_app::about::{self, About};
use qconvoy_app::catalog;
use qconvoy_app::keymap::{self, CommandId, Program};
use qconvoy_app::prefs::Channel;
use qconvoy_app::view::UpdateAsk;
use qconvoy_app::watchdog::record::{self, Mark};
use qconvoy_core::settings::{Mode, Settings};
use qconvoy_win::dialogs::crlf;
use qconvoy_win::form::Dialog;
use qconvoy_win::frame::{Frame, FrameController};
use qconvoy_win::icons;
use qconvoy_win::sys::controls::{self, Kind};
use qconvoy_win::sys::edits;
use qconvoy_win::sys::shell;

use super::harness::*;

pub const CASES: [(&str, fn()); 5] = [
    (
        "about_opens_inside_the_task_bound",
        about_opens_inside_the_task_bound,
    ),
    (
        "licenses_open_inside_the_task_bound",
        licenses_open_inside_the_task_bound,
    ),
    (
        "licenses_show_and_copy_the_full_text",
        licenses_show_and_copy_the_full_text,
    ),
    (
        "about_shows_every_line_of_its_details",
        about_shows_every_line_of_its_details,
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
        let before = Mark::now();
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
        let s = record::since(&before, record::Kind::Task);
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
            assert!(
                took < Duration::from_millis(100),
                "Licenses took {took:?}: open {open:?}, longest turn {turn:?}"
            );
        }
        w.close();
        pump(Duration::from_millis(20));
    }
}

const THIRD_PARTY: &str = include_str!("../../../../THIRD-PARTY.txt");

/// Copy puts the whole Licenses text on the clipboard while the edit is
/// still filling, and the edit ends holding all of it, past an edit's
/// 32,767-character default limit, with its first line still at the top.
/// The clipboard's text is restored after.
fn licenses_show_and_copy_the_full_text() {
    let f = fixture("licenses-text");
    let frame = &f.app.frame;
    let text = about::licenses();
    assert!(
        text.contains(THIRD_PARTY),
        "the bundle holds THIRD-PARTY.txt"
    );
    let shown = crlf(&text);
    assert!(
        shown.encode_utf16().count() > 32_767,
        "past the default limit"
    );
    let title = keymap::display(catalog::LICENSES);
    let w = qconvoy_win::dialogs::open_text(frame.window, frame.look(), &title, &text);
    let children = w.children();
    let body = children
        .iter()
        .copied()
        .find(|c| controls::is_edit(*c))
        .expect("the Licenses window has its text edit");
    let copy = children
        .iter()
        .copied()
        .find(|c| c.id() == 101)
        .expect("the Licenses window has Copy");
    let saved = shell::clipboard_text(w);
    controls::click(copy);
    let copied = pump_until(Duration::from_secs(2), || {
        shell::clipboard_text(w).is_some_and(|t| t == shown)
    });
    if let Some(saved) = saved {
        shell::copy_text(w, &saved).unwrap();
    }
    assert!(copied, "Copy put the full text on the clipboard");
    let filled = pump_until(Duration::from_secs(30), || body.text() == shown);
    assert!(filled, "the edit holds the full text");
    assert_eq!(edits::top_line(body), 0, "the first line stays at the top");
    w.close();
    pump(Duration::from_millis(20));
}

/// Opens About of `frame` and adds to `cut` each edit whose lines do not all
/// lie above its bottom edge and its horizontal scroll bar.
fn read_details<C: FrameController>(
    frame: &Frame<C>,
    zoom: u16,
    about: impl FnOnce(),
    cut: &mut Vec<String>,
) {
    about();
    let opened = || frame.dialogs.borrow().iter().copied().find(|d| d.exists());
    wait_for(|| holds(opened().is_some(), true, "About opened"));
    let dialog = opened().unwrap();
    let details = dialog
        .children()
        .into_iter()
        .find(|c| controls::is_edit(*c))
        .expect("the details");
    let lines = i32::try_from(details.text().lines().count()).unwrap();
    let bottom = controls::text_top(details) + lines * frame.ui.borrow().m.text;
    let height = details.client_size().1;
    println!("  {zoom} %: {lines} lines end at {bottom} of {height} px");
    if lines == 0 || bottom > height {
        cut.push(format!(
            "{zoom} %: {lines} lines end at {bottom} of {height} px"
        ));
    }
    dialog.close();
    drain(frame);
}

fn about_shows_every_line_of_its_details() {
    let r = fixture("about-details");
    let s = send_fixture("about-details");
    let mut cut = Vec::new();
    for zoom in qconvoy_app::ZOOM {
        let frame = &r.app.frame;
        frame.set_zoom(zoom);
        drain(frame);
        read_details(
            frame,
            zoom,
            || r.app.run_command(CommandId::About),
            &mut cut,
        );
        let frame = &s.app.frame;
        frame.set_zoom(zoom);
        drain(frame);
        read_details(
            frame,
            zoom,
            || s.app.run_command(CommandId::About),
            &mut cut,
        );
    }
    assert!(cut.is_empty(), "{cut:#?}");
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
    wait_for(|| holds(older.exists(), false, "the older dialog"));
    assert_eq!(
        frame.update_dialog.get(),
        newer,
        "the older destroy keeps the newer handle"
    );
    newer.close();
    wait_for(|| {
        holds(newer.exists(), false, "the newer dialog")?;
        holds(
            frame.update_dialog.get().is_none(),
            true,
            "the destroy clears the handle",
        )
    });
}
