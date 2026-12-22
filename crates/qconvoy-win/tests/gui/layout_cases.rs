//! Win32 cases of the row layout: in each form row of Receive and Send,
//! one top and one height for fields, buttons and drop-down lists, the
//! layout's gap between neighbors, square icon-only buttons, the buttons
//! after the fields in one column, the port separator, and an edit's text
//! on the label's line, at 100 % zoom and at 150 %; the icon gap of a text
//! button and the table header's name.

use std::time::Duration;

use qconvoy_app::catalog;
use qconvoy_win::sys::{Hwnd, Rect, buttons, controls, gdi, theme};

use super::harness::*;

pub const CASES: [(&str, fn()); 4] = [
    (
        "receive_rows_share_heights_gaps_and_columns",
        receive_rows_share_heights_gaps_and_columns,
    ),
    (
        "send_rows_share_heights_gaps_and_columns",
        send_rows_share_heights_gaps_and_columns,
    ),
    (
        "text_buttons_keep_a_gap_after_the_icon",
        text_buttons_keep_a_gap_after_the_icon,
    ),
    ("tables_name_their_header_row", tables_name_their_header_row),
];

/// Pixels an edit's text may sit off its label's text: a rounding of the
/// border at 150 %.
const BASELINE: i32 = 2;

pub fn rect(window: Hwnd, c: Hwnd) -> Rect {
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

/// Asserts the `:` between an address field and its port field: a gap
/// from each, its text centered on the row, and the port field named
/// "Port".
fn assert_separator(
    win: Hwnd,
    field: Hwnd,
    colon: Hwnd,
    port: Hwnd,
    m: &qconvoy_win::layout::Metrics,
    what: &str,
) {
    let (f, c, p) = (rect(win, field), rect(win, colon), rect(win, port));
    assert_eq!(colon.text(), catalog::PORT_SEPARATOR, "{what}");
    assert_eq!(c.x, f.x + f.w + m.gap, "{what}: a gap before the colon");
    assert_eq!(p.x, c.x + c.w + m.gap, "{what}: a gap after the colon");
    let (cy, py) = (c.y + c.h / 2, p.y + p.h / 2);
    assert!(
        (cy - py).abs() <= 1,
        "{what}: colon centered at {cy}, port at {py}"
    );
    assert_eq!(
        theme::accessible_name(port).as_deref(),
        Some("Port"),
        "{what}"
    );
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
        let field_edge = rect(win, w.key).x + rect(win, w.key).w;
        assert_eq!(
            rect(win, w.landing).x + rect(win, w.landing).w,
            field_edge,
            "fields end at one edge {at}"
        );
        assert_eq!(
            rect(win, w.port).x + rect(win, w.port).w,
            field_edge,
            "the port field ends the field column {at}"
        );
        assert_eq!(
            rect(win, w.allow).x + rect(win, w.allow).w,
            field_edge,
            "the Allow from field ends the field column {at}"
        );
        assert_eq!(
            rect(win, w.at_startup).x,
            column,
            "Receive at Startup starts the Browse column {at}"
        );
        assert_separator(
            win,
            w.bind,
            w.labels[2].0,
            w.port,
            &m,
            &format!("receive {at}"),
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
        assert_baseline(win, labels[3].0, w.allow, &format!("allow {at}"));
        assert_baseline(win, labels[4].0, w.landing, &format!("landing {at}"));
        assert_baseline(win, labels[6].0, w.key, &format!("key {at}"));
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
        assert_row(win, &[w.key, w.browse], m.line, m.gap, &format!("key {at}"));
        assert_row(
            win,
            &[w.sessions, w.show_key, w.enter_key],
            m.line,
            m.gap,
            &format!("fingerprint {at}"),
        );
        assert_eq!(
            rect(win, w.show_key).x,
            rect(win, w.browse).x,
            "Show Key starts the Browse column {at}"
        );
        assert_separator(
            win,
            w.host,
            w.labels[2].0,
            w.port,
            &m,
            &format!("send {at}"),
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
            rect(win, w.send).w,
            rect(win, w.cancel).w,
            "Send and Cancel widths {at}"
        );
        assert_eq!(
            rect(win, w.test).y,
            rect(win, w.send).y,
            "Test Connection on the action row {at}"
        );
        let field_edge = rect(win, w.key).x + rect(win, w.key).w;
        assert_eq!(
            rect(win, frame.profiles).x + rect(win, frame.profiles).w,
            field_edge,
            "the profile switcher ends the field column {at}"
        );
        for (field, what) in [(w.port, "port"), (w.sessions, "sessions")] {
            assert_eq!(
                rect(win, field).x + rect(win, field).w,
                field_edge,
                "the {what} field ends the field column {at}"
            );
        }
        assert_baseline(win, w.labels[1].0, w.host, &format!("host {at}"));
    }
}

fn text_buttons_keep_a_gap_after_the_icon() {
    let f = fixture("layout-icons");
    let w = &f.app.w;
    let side = gdi::small_icon(f.app.frame.window.dpi());
    let (iw, ih) = buttons::button_icon_size(w.browse_landing).expect("Browse has an icon");
    assert_eq!(
        (iw, ih),
        (side + side / 2, side),
        "Browse icon with its gap"
    );
    let (rw, rh) = buttons::button_icon_size(w.staging_reset).expect("the clear icon");
    assert_eq!((rw, rh), (side, side), "an icon-only button has no gap");
}

fn tables_name_their_header_row() {
    let f = fixture("layout-header");
    let log = qconvoy_app::labels::label(qconvoy_app::labels::Control::Part(
        qconvoy_app::labels::Part::ReceivedLog,
    ))
    .name;
    assert_eq!(
        theme::accessible_name(controls::header(f.app.w.table)).as_deref(),
        Some(catalog::column_headers(log).as_str())
    );
}
