//! The Receive window against the layout rules of `layout.md`.

use std::time::Duration;

use objc2_app_kit::NSView;
use objc2_foundation::NSSize;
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
    let rows: [Vec<&NSView>; 6] = [
        vec![&fr.profiles],
        vec![&w.bind, &w.port],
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
    for v in fr.content.subviews().iter() {
        if v.isHidden() {
            continue;
        }
        let (x, y, vw, vh) = frame(&v);
        assert!(
            x >= -SLACK
                && y >= -SLACK
                && x + vw <= size.width + SLACK
                && y + vh <= size.height + SLACK,
            "{what}: a control outside the window at {x},{y} {vw}x{vh}"
        );
    }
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
