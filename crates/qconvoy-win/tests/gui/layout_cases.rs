//! Win32 cases of the row layout: in each button row of Receive and Send,
//! one top and one height for fields, buttons and drop-down lists, the
//! layout's gap between neighbors, square icon-only buttons, the buttons
//! after the fields in one column, and an edit's text on the label's line,
//! at 100 % zoom and at 150 %.

use std::time::Duration;

use qconvoy_win::sys::{Hwnd, Rect, controls};

use super::harness::*;

pub const CASES: [(&str, fn()); 2] = [
    (
        "receive_rows_share_heights_gaps_and_columns",
        receive_rows_share_heights_gaps_and_columns,
    ),
    (
        "send_rows_share_heights_gaps_and_columns",
        send_rows_share_heights_gaps_and_columns,
    ),
];

/// Pixels an edit's text may sit off its label's text: a rounding of the
/// border at 150 %.
const BASELINE: i32 = 2;

fn rect(window: Hwnd, c: Hwnd) -> Rect {
    c.rect_in(window)
}

/// Asserts that `row` is one band `line` high, neighbors `gap` apart.
fn assert_row(window: Hwnd, row: &[Hwnd], line: i32, gap: i32, what: &str) {
    let rects: Vec<Rect> = row.iter().map(|c| rect(window, *c)).collect();
    for (i, r) in rects.iter().enumerate() {
        assert_eq!(r.y, rects[0].y, "{what}: control {i} top");
        assert_eq!(r.h, line, "{what}: control {i} height");
    }
    for (i, pair) in rects.windows(2).enumerate() {
        assert_eq!(
            pair[1].x - (pair[0].x + pair[0].w),
            gap,
            "{what}: gap after control {i}"
        );
    }
}

/// Asserts that `edit`'s text starts within [`BASELINE`] of `label`'s.
fn assert_baseline(window: Hwnd, label: Hwnd, edit: Hwnd, what: &str) {
    let label_top = rect(window, label).y;
    let (_, screen) = edit.to_screen(0, controls::text_top(edit));
    let (_, origin) = window.to_screen(0, 0);
    let text_top = screen - origin;
    assert!(
        (text_top - label_top).abs() <= BASELINE,
        "{what}: edit text at {text_top}, label text at {label_top}"
    );
}

fn receive_rows_share_heights_gaps_and_columns() {
    let f = fixture("layout-receive");
    let (frame, w) = (&f.app.frame, &f.app.w);
    for zoom in [100, 150] {
        frame.set_zoom(zoom);
        pump(Duration::from_millis(20));
        let m = frame.ui.borrow().m;
        let win = frame.window;
        let at = format!("at {zoom} %");
        assert_eq!(rect(win, frame.profiles).h, m.line, "profiles {at}");
        assert_row(
            win,
            &[w.landing, w.browse_landing],
            m.line,
            m.gap,
            &format!("landing {at}"),
        );
        assert_row(
            win,
            &[w.staging, w.staging_reset, w.browse_staging],
            m.line,
            m.gap,
            &format!("staging {at}"),
        );
        assert_row(
            win,
            &[w.key, w.browse_key],
            m.line,
            m.gap,
            &format!("key {at}"),
        );
        assert_row(
            win,
            &[frame.fingerprint, w.generate_key, w.export_key],
            m.line,
            m.gap,
            &format!("fingerprint {at}"),
        );
        assert_row(
            win,
            &[w.show_in_folder, w.copy_path, w.remove],
            m.line,
            m.gap,
            &format!("log buttons {at}"),
        );
        assert_row(
            win,
            &[w.receive, w.stop],
            m.line,
            m.gap,
            &format!("Receive and Stop {at}"),
        );
        let reset = rect(win, w.staging_reset);
        assert_eq!(reset.w, reset.h, "the reset button is square {at}");
        let column = rect(win, w.browse_landing).x;
        for b in [w.browse_staging, w.browse_key, w.generate_key] {
            assert_eq!(rect(win, b).x, column, "Browse column {at}");
        }
        assert_eq!(
            rect(win, w.landing).x + rect(win, w.landing).w,
            rect(win, w.key).x + rect(win, w.key).w,
            "fields end at one edge {at}"
        );
        let (min_w, _) = w.min_size(frame);
        let one_row = rect(win, w.receive).y == rect(win, w.remove).y;
        println!(
            "  {at}: client {} px, work area {} px, Receive and Stop {}",
            win.client_size().0,
            win.work_area().w,
            if one_row {
                "on the log row"
            } else {
                "on their own row"
            }
        );
        assert!(
            one_row || rect(win, w.receive).y > rect(win, w.remove).y,
            "Receive and Stop on or below the log row {at}"
        );
        let inner_right = win.client_size().0 - m.pad;
        let stop = rect(win, w.stop);
        assert_eq!(
            rect(win, w.receive).w,
            stop.w,
            "Receive and Stop widths {at}"
        );
        // Stop ends at the right edge on either row, and the window stays
        // within the work area after the zoom grew it.
        assert_eq!(stop.x + stop.w, inner_right, "Stop at the right {at}");
        assert!(
            win.window_rect().w <= win.work_area().w,
            "the window fits the work area {at}"
        );
        let frame_w = win.window_rect().w - win.client_size().0;
        assert!(
            win.client_size().0 >= min_w.min(win.work_area().w - frame_w),
            "the zoom grew the window toward its minimum {at}"
        );
        if w.no_open.visible() {
            let hint = rect(win, w.no_open);
            assert!(
                hint.x + hint.w <= rect(win, w.receive).x,
                "the hint ends before Receive {at}"
            );
        }
        let labels = &w.labels;
        assert_baseline(win, labels[3].0, w.landing, &format!("landing {at}"));
        assert_baseline(win, labels[5].0, w.key, &format!("key {at}"));
    }
}

fn send_rows_share_heights_gaps_and_columns() {
    let f = send_fixture("layout-send");
    let (frame, w) = (&f.app.frame, &f.app.w);
    for zoom in [100, 150] {
        frame.set_zoom(zoom);
        pump(Duration::from_millis(20));
        let m = frame.ui.borrow().m;
        let win = frame.window;
        let at = format!("at {zoom} %");
        assert_eq!(rect(win, frame.profiles).h, m.line, "profiles {at}");
        assert_eq!(rect(win, w.sessions).h, m.line, "sessions {at}");
        assert_eq!(
            rect(win, w.sessions).y,
            rect(win, frame.fingerprint).y,
            "sessions on the fingerprint row {at}"
        );
        assert_row(
            win,
            &[w.key, w.browse, w.show_key, w.enter_key],
            m.line,
            m.gap,
            &format!("key {at}"),
        );
        assert_row(
            win,
            &[w.add_files, w.add_folder, w.remove, w.delete],
            m.line,
            m.gap,
            &format!("table buttons {at}"),
        );
        assert_row(
            win,
            &[w.send, w.cancel],
            m.line,
            m.gap,
            &format!("Send and Cancel {at}"),
        );
        assert_eq!(
            rect(win, w.test).y,
            rect(win, w.send).y,
            "Test Connection on the action row {at}"
        );
        assert_eq!(
            rect(win, w.host).x + rect(win, w.host).w,
            rect(win, w.key).x + rect(win, w.key).w,
            "fields end at one edge {at}"
        );
        assert_baseline(win, w.labels[1].0, w.host, &format!("host {at}"));
    }
}
