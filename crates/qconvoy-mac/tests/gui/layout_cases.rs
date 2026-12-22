//! The Receive and Send windows against the layout rules of `layout.md`.

use std::time::Duration;

use objc2_app_kit::{NSTextField, NSView, NSWindow};
use objc2_foundation::NSSize;
use qconvoy_app::catalog;
use qconvoy_app::keymap::CommandId;
use qconvoy_mac::widgets::{self, frame};

use super::harness::*;

/// Alignment rectangles agree to within this many points.
const SLACK: f64 = 1.0;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= SLACK
}

fn right(v: &NSView) -> f64 {
    let (x, _, w, _) = frame(v);
    x + w
}

/// Checks the rules at the window's current size and zoom.
fn check(f: &Fixture, what: &str) {
    let w = &f.app.w;
    let fr = &f.app.frame;
    let size = fr.content.frame().size;
    let u = widgets::unit();
    let rows: [Vec<&NSView>; 7] = [
        vec![&fr.profiles],
        vec![&w.bind, &w.port],
        vec![&w.allow],
        vec![&w.landing, &w.browse_landing],
        vec![&w.staging, &w.staging_reset, &w.browse_staging],
        vec![&w.key, &w.browse_key],
        vec![&fr.fingerprint, &w.generate_key, &w.export_key],
    ];
    for (i, row) in rows.iter().enumerate() {
        let (_, y0, _, h0) = frame(row[0]);
        for v in row {
            let (_, y, _, h) = frame(v);
            assert!(
                close(y, y0) && close(h, h0),
                "{what}: row {i} one top and height"
            );
        }
    }
    let (_, _, cw, ch) = frame(&w.staging_reset);
    assert!(close(cw, ch), "{what}: the clear button is square");
    let edge = right(&w.port);
    for v in [
        &fr.profiles as &NSView,
        &w.allow,
        &w.landing,
        &w.staging_reset,
        &w.key,
        &fr.fingerprint,
    ] {
        assert!(close(right(v), edge), "{what}: fields end at one edge");
    }
    let column = frame(&w.browse_landing).0;
    for v in [
        &w.browse_staging as &NSView,
        &w.browse_key,
        &w.at_startup,
        &w.allow_error,
        &w.generate_key,
    ] {
        assert!(close(frame(v).0, column), "{what}: one button column");
    }
    assert!(
        close(frame(&w.receive).2, frame(&w.stop).2),
        "{what}: Receive and Stop one width"
    );
    assert!(
        close(right(&w.stop), size.width - 2.0 * u),
        "{what}: Stop at the right"
    );
    let wrapped = frame(&w.stop).1 > frame(&w.show_in_folder).1 + SLACK;
    let need = [&w.show_in_folder, &w.copy_path, &w.remove]
        .iter()
        .map(|b| frame(b).2)
        .sum::<f64>()
        + 3.0 * u
        + 2.0 * frame(&w.stop).2
        + u;
    assert_eq!(
        wrapped,
        need > size.width - 4.0 * u,
        "{what}: Receive and Stop wrap only when needed"
    );
    assert!(
        frame(&w.scroll).3 >= widgets::scaled(widgets::TABLE_MIN) - SLACK,
        "{what}: the table keeps its least height"
    );
    shows_fingerprint(&fr.fingerprint, what);
    inside(&fr.content, what);
}

/// `field` shows the widest fingerprint whole.
fn shows_fingerprint(field: &NSTextField, what: &str) {
    let shown = text(field);
    widgets::set_text(field, catalog::SAMPLE_FINGERPRINT);
    let need = field.cell().map_or(f64::MAX, |c| c.cellSize().width);
    widgets::set_text(field, &shown);
    let have = field.frame().size.width;
    assert!(
        need <= have + SLACK,
        "{what}: the fingerprint field is {have} pt, a fingerprint needs {need}"
    );
}

/// Every shown subview of `parent` lies inside it.
fn inside(parent: &NSView, what: &str) {
    let size = parent.frame().size;
    for v in parent.subviews().iter() {
        if v.isHidden() {
            continue;
        }
        let (x, y, vw, vh) = frame(&v);
        assert!(
            x >= -SLACK
                && y >= -SLACK
                && x + vw <= size.width + SLACK
                && y + vh <= size.height + SLACK,
            "{what}: a control outside its parent at {x},{y} {vw}x{vh}"
        );
    }
}

/// Checks the Send window's rules at its current size and zoom.
fn check_send(f: &SendFixture, what: &str) {
    let w = &f.app.w;
    let fr = &f.app.frame;
    let size = fr.content.frame().size;
    let u = widgets::unit();
    let rows: [Vec<&NSView>; 4] = [
        vec![&fr.profiles],
        vec![&w.host, &w.port],
        vec![&w.key, &w.browse],
        vec![&fr.fingerprint, &w.sessions, &w.show_key, &w.enter_key],
    ];
    for (i, row) in rows.iter().enumerate() {
        let (_, y0, _, h0) = frame(row[0]);
        for v in row {
            let (_, y, _, h) = frame(v);
            assert!(
                close(y, y0) && close(h, h0),
                "{what}: row {i} one top and height"
            );
        }
    }
    let edge = right(&w.port);
    for v in [&fr.profiles as &NSView, &w.key, &w.sessions] {
        assert!(close(right(v), edge), "{what}: fields end at one edge");
    }
    assert!(
        close(frame(&w.port).2, frame(&w.sessions).2),
        "{what}: Sessions as wide as the port field"
    );
    assert!(
        close(frame(&w.browse).0, frame(&w.show_key).0),
        "{what}: one button column"
    );
    assert!(
        close(frame(&w.send).2, frame(&w.cancel).2),
        "{what}: Send and Cancel one width"
    );
    assert!(
        close(right(&w.cancel), size.width - 2.0 * u),
        "{what}: Cancel at the right"
    );
    assert!(
        frame(&w.scroll).3 >= widgets::scaled(widgets::TABLE_MIN) - SLACK,
        "{what}: the table keeps its least height"
    );
    shows_fingerprint(&fr.fingerprint, what);
    inside(&fr.content, what);
    inside(&w.files_page, what);
}

pub fn receive_rows_share_heights_columns_and_wrap() {
    let f = fixture("layout");
    for zoom in [100, 150] {
        if zoom == 150 {
            for _ in 0..3 {
                (f.app.frame.run)(CommandId::ZoomIn);
            }
            pump(Duration::from_millis(50));
        }
        assert_eq!(widgets::zoom(), zoom);
        f.app
            .frame
            .window
            .setContentSize(NSSize::new(1100.0, 760.0));
        pump(Duration::from_millis(50));
        check(&f, &format!("{zoom} % at 1100 by 760"));
        let least = f.app.frame.window.contentMinSize();
        f.app.frame.window.setContentSize(least);
        pump(Duration::from_millis(50));
        check(&f, &format!("{zoom} % at the least size {least:?}"));
    }
    (f.app.frame.run)(CommandId::ZoomReset);
}

pub fn send_rows_share_heights_columns() {
    let f = send_fixture("send-layout");
    for zoom in [100, 150] {
        if zoom == 150 {
            for _ in 0..3 {
                (f.app.frame.run)(CommandId::ZoomIn);
            }
            pump(Duration::from_millis(50));
        }
        assert_eq!(widgets::zoom(), zoom);
        f.app
            .frame
            .window
            .setContentSize(NSSize::new(1100.0, 760.0));
        pump(Duration::from_millis(50));
        check_send(&f, &format!("Send {zoom} % at 1100 by 760"));
        let least = f.app.frame.window.contentMinSize();
        f.app.frame.window.setContentSize(least);
        pump(Duration::from_millis(50));
        check_send(&f, &format!("Send {zoom} % at the least size {least:?}"));
    }
    (f.app.frame.run)(CommandId::ZoomReset);
}

pub fn the_first_display_is_laid_out() {
    let f = fixture("first-layout");
    check(&f, "Receive at its first display");
    drop(f);
    let f = send_fixture("send-first-layout");
    check_send(&f, "Send at its first display");
}

/// The content is at least the window's least size.
fn fits_least(window: &NSWindow, content: &NSView, what: &str) {
    let size = content.frame().size;
    let least = window.contentMinSize();
    assert!(
        size.width + SLACK >= least.width && size.height + SLACK >= least.height,
        "{what}: {size:?} below the least size {least:?}"
    );
}

fn zoom_to_150(run: &dyn Fn(CommandId)) {
    for _ in 0..3 {
        run(CommandId::ZoomIn);
    }
    pump(Duration::from_millis(50));
    assert_eq!(widgets::zoom(), 150);
}

pub fn a_zoom_grows_the_window_to_its_least_size() {
    let f = fixture("zoom-grow");
    zoom_to_150(&*f.app.frame.run);
    fits_least(&f.app.frame.window, &f.app.frame.content, "Receive 150 %");
    check(&f, "Receive 150 % after the zoom");
    (f.app.frame.run)(CommandId::ZoomReset);
    drop(f);
    let f = send_fixture("send-zoom-grow");
    zoom_to_150(&*f.app.frame.run);
    fits_least(&f.app.frame.window, &f.app.frame.content, "Send 150 %");
    check_send(&f, "Send 150 % after the zoom");
    (f.app.frame.run)(CommandId::ZoomReset);
}
