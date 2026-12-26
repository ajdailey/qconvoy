//! What the zoom scales besides fonts and spacing: button bezels, button
//! icons, pop-up text, table rows and headers; the windows it sets fonts in,
//! and its task bound.

use std::time::Duration;

use objc2_app_kit::{NSButton, NSTextField};
use qconvoy_app::keymap::CommandId;
use qconvoy_app::parts;
use qconvoy_app::watchdog::record::{self, Kind, Mark};
use qconvoy_mac::widgets::{self, frame};

use super::harness::*;

/// Drawn edges agree with alignment rectangles to within this many points.
const DRAWN: f64 = 1.5;

/// The top and bottom of `b`'s drawn bezel in its parent, y down: the
/// pixels of a column 5 pt inside its left edge, past the corner rounding
/// and before the icon, with over half the column's highest alpha. A fixed
/// cut misses the macOS 27 look, whose bezel peaks near 0.08 alpha where
/// the older look reaches 1.0.
fn bezel(b: &NSButton) -> (f64, f64) {
    let bounds = b.bounds();
    let rep = b
        .bitmapImageRepForCachingDisplayInRect(bounds)
        .expect("a bitmap of the button");
    b.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
    let scale = rep.pixelsHigh() as f64 / bounds.size.height;
    let fr = b.frame();
    let x = ((frame(b).0 - fr.origin.x + 5.0) * scale) as isize;
    let alpha: Vec<f64> = (0..rep.pixelsHigh())
        .map(|y| rep.colorAtX_y(x, y).map_or(0.0, |c| c.alphaComponent()))
        .collect();
    let peak = alpha.iter().copied().fold(0.0, f64::max);
    let rows: Vec<usize> = (0..alpha.len())
        .filter(|&y| peak > 0.01 && alpha[y] > peak / 2.0)
        .collect();
    let (Some(top), Some(bottom)) = (rows.first(), rows.last()) else {
        panic!("no bezel drawn on {}", b.title());
    };
    (
        fr.origin.y + *top as f64 / scale,
        fr.origin.y + (*bottom + 1) as f64 / scale,
    )
}

/// `b`'s bezel spans `field`'s row.
fn spans(b: &NSButton, field: &NSTextField, what: &str) {
    let (top, bottom) = bezel(b);
    let (_, y, _, h) = frame(field);
    assert!(
        (top - y).abs() <= DRAWN && (bottom - (y + h)).abs() <= DRAWN,
        "{what}: {} drawn from {top} to {bottom}, its field from {y} to {}",
        b.title(),
        y + h
    );
}

pub fn button_bezels_span_their_row_at_each_zoom() {
    let f = fixture("bezels");
    let w = &f.app.w;
    (f.app.frame.run)(CommandId::ThemeLight);
    f.app
        .frame
        .window
        .setContentSize(objc2_foundation::NSSize::new(1100.0, 760.0));
    for zoom in [100, 150] {
        if zoom == 150 {
            for _ in 0..3 {
                (f.app.frame.run)(CommandId::ZoomIn);
            }
        }
        wait_zoom(zoom);
        let what = format!("{zoom} %");
        spans(&w.browse_landing, &w.landing, &what);
        spans(&w.browse_key, &w.key, &what);
        spans(&w.generate_key, &f.app.frame.fingerprint, &what);
        for b in [&w.browse_landing, &w.generate_key, &w.receive] {
            let side = b.image().map_or(0.0, |i| i.size().width);
            assert!(
                (side - widgets::scaled(16.0)).abs() < 0.5,
                "{what}: {} icon {side} pt",
                b.title()
            );
        }
    }
    (f.app.frame.run)(CommandId::ZoomReset);
    (f.app.frame.run)(CommandId::ThemeSystem);
}

/// The top and bottom of the ink (pixels darker than the bezel's fill) in
/// `b`'s middle, inside its bezel and left of a pop-up's arrows, in its
/// parent, y down.
fn ink(b: &NSButton) -> (f64, f64) {
    let (top, bottom) = bezel(b);
    let bounds = b.bounds();
    let rep = b
        .bitmapImageRepForCachingDisplayInRect(bounds)
        .expect("a bitmap of the button");
    b.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
    let scale = rep.pixelsHigh() as f64 / bounds.size.height;
    let fr = b.frame();
    let px = |v: f64| (v * scale) as isize;
    let (x0, x1) = (px(8.0), px(bounds.size.width * 0.6));
    let (y0, y1) = (px(top - fr.origin.y + 2.0), px(bottom - fr.origin.y - 2.0));
    let dark = |x: isize, y: isize| {
        rep.colorAtX_y(x, y).is_some_and(|c| {
            c.colorUsingColorSpace(&objc2_app_kit::NSColorSpace::sRGBColorSpace())
                .is_some_and(|c| {
                    c.alphaComponent() > 0.5
                        && c.redComponent() + c.greenComponent() + c.blueComponent() < 2.4
                })
        })
    };
    let rows: Vec<isize> = (y0..y1).filter(|y| (x0..x1).any(|x| dark(x, *y))).collect();
    let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
        panic!("no text drawn on {}", b.title());
    };
    (
        fr.origin.y + *first as f64 / scale,
        fr.origin.y + (*last + 1) as f64 / scale,
    )
}

pub fn popup_text_centers_in_its_bezel() {
    let f = fixture("popup-center");
    (f.app.frame.run)(CommandId::ThemeLight);
    f.app
        .frame
        .window
        .setContentSize(objc2_foundation::NSSize::new(1100.0, 760.0));
    for zoom in [100, 150] {
        if zoom == 150 {
            for _ in 0..3 {
                (f.app.frame.run)(CommandId::ZoomIn);
            }
        }
        wait_zoom(zoom);
        let p = &f.app.frame.profiles;
        let (top, bottom) = bezel(p);
        let (t, b) = ink(p);
        let (_, y, _, h) = frame(p);
        println!(
            "gui: {zoom} % Profile row {y}..{}, bezel {top}..{bottom}, text {t}..{b}",
            y + h
        );
        let off = (t + b) / 2.0 - (top + bottom) / 2.0;
        assert!(
            off.abs() <= widgets::scaled(2.0),
            "{zoom} %: the Profile text center {off} pt from its bezel's"
        );
    }
    (f.app.frame.run)(CommandId::ZoomReset);
    (f.app.frame.run)(CommandId::ThemeSystem);
}

pub fn table_rows_and_headers_follow_the_zoom() {
    let f = send_fixture("table-zoom");
    f.add_rows(&["a.txt"]);
    let t = &f.app.w.table;
    (f.app.frame.run)(CommandId::ThemeLight);
    wait_theme(&f.app.frame.content, false);
    let header_h = || t.headerView().map_or(0.0, |h| h.frame().size.height);
    let (font_100, height_100) = (title_height(t), header_h());
    for _ in 0..3 {
        (f.app.frame.run)(CommandId::ZoomIn);
    }
    wait_zoom(150);
    #[allow(deprecated, reason = "the tables are cell-based")]
    let cell = t.preparedCellAtColumn_row(0, 0).expect("a cell");
    let size = cell.font().map_or(0.0, |f| f.pointSize());
    assert!(
        (size - widgets::scaled(widgets::BODY)).abs() < 0.5,
        "row font {size} pt at 150 %"
    );
    let body = widgets::font(widgets::Weight::Body);
    let row = t.rectOfRow(0).size.height;
    assert!(
        row >= body.ascender() - body.descender(),
        "row {row} pt at 150 %"
    );
    let font_150 = title_height(t);
    assert!(
        font_150 >= 1.3 * font_100,
        "header title {font_100} pt high at 100 %, {font_150} pt at 150 %"
    );
    let height_150 = header_h();
    assert!(
        height_150 >= 1.4 * height_100,
        "header {height_100} pt high at 100 %, {height_150} pt at 150 %"
    );
    (f.app.frame.run)(CommandId::ZoomReset);
    (f.app.frame.run)(CommandId::ThemeSystem);
}

/// The height of the dark pixels in the first column's header, in points:
/// the drawn title's glyphs in Light.
fn title_height(t: &objc2_app_kit::NSTableView) -> f64 {
    let header = t.headerView().expect("a header");
    let rect = header.headerRectOfColumn(0);
    let rep = header
        .bitmapImageRepForCachingDisplayInRect(rect)
        .expect("a bitmap of the header");
    header.cacheDisplayInRect_toBitmapImageRep(rect, &rep);
    let scale = rep.pixelsHigh() as f64 / rect.size.height;
    let dark = |x: isize, y: isize| {
        rep.colorAtX_y(x, y).is_some_and(|c| {
            c.colorUsingColorSpace(&objc2_app_kit::NSColorSpace::sRGBColorSpace())
                .is_some_and(|c| {
                    c.alphaComponent() > 0.5
                        && c.redComponent() + c.greenComponent() + c.blueComponent() < 1.5
                })
        })
    };
    let rows: Vec<isize> = (0..rep.pixelsHigh())
        .filter(|y| (0..rep.pixelsWide()).any(|x| dark(x, *y)))
        .collect();
    match (rows.first(), rows.last()) {
        (Some(top), Some(bottom)) => (bottom - top + 1) as f64 / scale,
        _ => 0.0,
    }
}

/// A zoom sets fonts in open windows only: an ended sheet's controls and a
/// quit window's leave the zoom list, even while the window lives on.
/// Prints each zoom task's parts; the 100 ms bound is asserted in a release
/// build.
pub fn a_zoom_keeps_the_task_bound() {
    let f = send_fixture("zoom-bound");
    let window = f.app.frame.window.clone();
    assert!(
        widgets::zoomed_controls(&window) > 0,
        "the window's controls"
    );
    (f.app.frame.run)(CommandId::About);
    assert!(
        pump_until(Duration::from_secs(30), || window.attachedSheet().is_some()),
        "About opens"
    );
    let about = window.attachedSheet().expect("the About sheet");
    assert!(widgets::zoomed_controls(&about) > 0, "About's controls");
    end_sheets(&window);
    assert_eq!(widgets::zoomed_controls(&about), 0, "an ended sheet's");
    let before = Mark::now();
    for id in [
        CommandId::ZoomIn,
        CommandId::ZoomIn,
        CommandId::ZoomIn,
        CommandId::ZoomReset,
    ] {
        (f.app.frame.run)(id);
    }
    for line in parts::recent().iter().filter(|l| l.contains(" Zoom")) {
        println!("gui: {line}");
    }
    let s = record::since(&before, Kind::Task);
    if !cfg!(debug_assertions) {
        assert!(s.is_empty(), "{s:#?}");
    }
    drop(f);
    assert_eq!(widgets::zoomed_controls(&window), 0, "a quit window's");
}
