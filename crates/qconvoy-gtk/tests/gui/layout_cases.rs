//! Display cases of the layout rules a test reads from widget bounds: the
//! Browse column, one field edge, one height for the fields and buttons of
//! a row, square icon-only buttons, Receive and Stop below the log buttons
//! only in a window too narrow for both, and every control inside the
//! window at its minimum size, at zoom 100 % and 150 %. `GDK_SCALE` changes
//! device pixels only, so these logical bounds hold at every scale.

use gtk4::graphene::Rect;
use gtk4::prelude::*;
use qconvoy_app::keymap::CommandId;
use qconvoy_gtk::frame::{Frame, FrameController};

use super::harness::*;
use super::{receive_cases, send_cases};

/// Bounds differ by less than this, in logical pixels, to count as equal.
const SAME: f32 = 0.5;

fn bounds(w: &impl IsA<gtk4::Widget>, top: &impl IsA<gtk4::Widget>) -> Rect {
    w.compute_bounds(top).expect("the widget is in the window")
}

fn assert_near(a: f32, b: f32, what: &str) {
    assert!((a - b).abs() < SAME, "{what}: {a} against {b}");
}

/// Asserts that `row` is one band: one top, one height.
fn assert_band(top: &gtk4::Window, row: &[&gtk4::Widget], what: &str) {
    let first = bounds(row[0], top);
    for (i, w) in row.iter().enumerate() {
        let r = bounds(*w, top);
        assert_near(r.y(), first.y(), &format!("{what}: control {i} top"));
        assert_near(
            r.height(),
            first.height(),
            &format!("{what}: control {i} height"),
        );
    }
}

/// Asserts that every widget in `list` lies inside `top`'s content.
fn assert_inside(top: &gtk4::Window, list: &[&gtk4::Widget], what: &str) {
    let (w, h) = (top.width() as f32, top.height() as f32);
    for (i, c) in list.iter().enumerate() {
        let r = bounds(*c, top);
        assert!(
            r.x() >= -SAME
                && r.y() >= -SAME
                && r.x() + r.width() <= w + SAME
                && r.y() + r.height() <= h + SAME,
            "{what}: control {i} at {r:?} outside {w} x {h}"
        );
    }
}

/// Zooms through the View commands, as the menu does: 150 % is three steps
/// in from 100 %.
fn zoom_to<C: FrameController>(frame: &std::rc::Rc<Frame<C>>, percent: u16) {
    frame.run_command(CommandId::ZoomReset);
    if percent == 150 {
        for _ in 0..3 {
            frame.run_command(CommandId::ZoomIn);
        }
    }
    settle_size(frame.window.upcast_ref());
}

/// Asserts the fingerprint is a read-only field Tab reaches, as tall as the
/// key field and ending at its edge.
fn assert_fingerprint_field(fp: &gtk4::Entry, key: &gtk4::Entry, top: &gtk4::Window, at: &str) {
    assert!(!fp.is_editable(), "the fingerprint is read-only {at}");
    assert!(fp.grab_focus(), "the fingerprint takes the focus {at}");
    let focused = gtk4::prelude::GtkWindowExt::focus(top).expect("a focused widget");
    assert!(
        focused.is_ancestor(fp) || focused == *fp.upcast_ref::<gtk4::Widget>(),
        "the focus is in the fingerprint {at}"
    );
    assert_eq!(fp.accessible_role(), gtk4::AccessibleRole::TextBox, "{at}");
    let (f, k) = (bounds(fp, top), bounds(key, top));
    assert_near(f.height(), k.height(), &format!("fingerprint height {at}"));
    assert_near(
        f.x() + f.width(),
        k.x() + k.width(),
        &format!("fingerprint edge {at}"),
    );
}

/// Asserts the `:` before `port`: a unit from the address field and from
/// the port field, centered on the row; the port field shows "Port" while
/// empty.
fn assert_separator(field: &gtk4::Entry, port: &gtk4::Entry, top: &gtk4::Window, at: &str) {
    let colon = port
        .prev_sibling()
        .and_downcast::<gtk4::Label>()
        .expect("a label before the port field");
    assert_eq!(colon.text(), qconvoy_app::catalog::PORT_SEPARATOR, "{at}");
    assert_eq!(port.placeholder_text().as_deref(), Some("Port"), "{at}");
    let (f, c, p) = (bounds(field, top), bounds(&colon, top), bounds(port, top));
    let unit = qconvoy_gtk::widgets::UNIT as f32;
    assert_near(
        c.x(),
        f.x() + f.width() + unit,
        &format!("gap before the colon {at}"),
    );
    assert_near(
        p.x(),
        c.x() + c.width() + unit,
        &format!("gap after the colon {at}"),
    );
    let (cy, py) = (c.y() + c.height() / 2.0, p.y() + p.height() / 2.0);
    assert!(
        (cy - py).abs() <= 1.0,
        "colon centered at {cy}, port at {py} {at}"
    );
}

/// Settles `top` until a round of a painted frame, an X server round trip
/// and another painted frame leaves its size as it was: a resize the
/// window asks for in one frame takes effect when the server's configure
/// event arrives, and a new width can change the least height.
fn settle_size(top: &gtk4::Window) {
    for _ in 0..10 {
        let before = (top.width(), top.height());
        settle(top);
        WidgetExt::display(top).sync();
        settle(top);
        if (top.width(), top.height()) == before {
            return;
        }
    }
    panic!("the window size changes after 10 rounds");
}

/// Sets `top`'s default size, 1100 by 760 or with `least` 1 by 1, which
/// the window raises to its least size, settles its size and waits until
/// every square button is square.
fn resize(top: &gtk4::Window, least: bool) {
    let (dw, dh) = if least { (1, 1) } else { (1100, 760) };
    top.set_default_size(dw, dh);
    settle_size(top);
    wait_for(|| {
        let mut all = Vec::new();
        descendants(top.upcast_ref(), &mut all);
        match all
            .iter()
            .filter(|b| b.is_mapped() && b.has_css_class("qconvoy-square"))
            .map(|b| bounds(b, top))
            .find(|r| (r.width() - r.height()).abs() >= SAME)
        {
            None => Ok(()),
            Some(r) => Err(format!("a square button is {r:?}")),
        }
    });
}

pub fn receive_rows_share_heights_columns_and_wrap() {
    let f = receive_cases::fixture("layout-receive");
    let (frame, w) = (&f.app.frame, &f.app.w);
    let top: &gtk4::Window = frame.window.upcast_ref();
    for zoom in [100, 150] {
        zoom_to(frame, zoom);
        for least in [false, true] {
            resize(top, least);
            let at = format!("at {zoom} %{}", if least { ", least size" } else { "" });
            assert_band(
                top,
                &[w.landing.upcast_ref(), w.browse_landing.upcast_ref()],
                &format!("landing {at}"),
            );
            assert_band(
                top,
                &[
                    w.staging.upcast_ref(),
                    w.staging_reset.upcast_ref(),
                    w.browse_staging.upcast_ref(),
                ],
                &format!("staging {at}"),
            );
            assert_band(
                top,
                &[w.key.upcast_ref(), w.browse_key.upcast_ref()],
                &format!("key {at}"),
            );
            assert_band(
                top,
                &[w.bind.upcast_ref(), w.port.upcast_ref()],
                &format!("listen {at}"),
            );
            assert_near(
                bounds(&frame.profiles, top).height(),
                bounds(&w.bind, top).height(),
                &format!("profile drop-down height {at}"),
            );
            let reset = bounds(&w.staging_reset, top);
            assert_near(reset.width(), reset.height(), &format!("square clear {at}"));
            let column = bounds(&w.browse_landing, top).x();
            for b in [&w.browse_staging, &w.browse_key, &w.generate_key] {
                assert_near(bounds(b, top).x(), column, &format!("Browse column {at}"));
            }
            let edge = |r: Rect| r.x() + r.width();
            assert_near(
                edge(bounds(&w.landing, top)),
                edge(bounds(&w.key, top)),
                &format!("fields end at one edge {at}"),
            );
            assert_near(
                edge(reset),
                edge(bounds(&w.key, top)),
                &format!("the clear button ends the field column {at}"),
            );
            assert_near(
                edge(bounds(&w.port, top)),
                edge(bounds(&w.key, top)),
                &format!("the port field ends the field column {at}"),
            );
            assert_near(
                edge(bounds(&w.allow, top)),
                edge(bounds(&w.key, top)),
                &format!("the Allow from field ends the field column {at}"),
            );
            assert_fingerprint_field(&frame.fingerprint, &w.key, top, &at);
            assert_separator(&w.bind, &w.port, top, &at);
            assert_near(
                bounds(&w.at_startup, top).x(),
                column,
                &format!("Receive at Startup starts the Browse column {at}"),
            );
            let (rx, sx) = (bounds(&w.receive, top), bounds(&w.stop, top));
            assert_near(
                rx.width(),
                sx.width(),
                &format!("Receive and Stop widths {at}"),
            );
            let remove = bounds(&w.remove, top);
            let row = bounds(&w.log_row, top);
            assert_near(edge(sx), edge(row), &format!("Stop at the right {at}"));
            let (_, left) = w.show_in_folder.parent().unwrap().preferred_size();
            let (_, right) = w.receive.parent().unwrap().preferred_size();
            let need = (left.width() + right.width() + 6) as f32;
            let one_row = (rx.y() - remove.y()).abs() < SAME;
            println!(
                "  {at}: window {} px, log row {} px, both groups {need} px, Receive and Stop {}",
                top.width(),
                row.width(),
                if one_row {
                    "on the log row"
                } else {
                    "on their own row"
                }
            );
            assert_eq!(
                one_row,
                row.width() + SAME >= need,
                "Receive and Stop wrap only below both groups' width {at}"
            );
            assert_inside(
                top,
                &[
                    frame.profiles.upcast_ref(),
                    w.at_startup.upcast_ref(),
                    w.export_key.upcast_ref(),
                    w.table_scroll.upcast_ref(),
                    w.stop.upcast_ref(),
                    frame.status.upcast_ref(),
                ],
                &at,
            );
            assert!(
                bounds(&w.table_scroll, top).height() >= qconvoy_gtk::widgets::TABLE_MIN as f32,
                "the log keeps its least height {at}"
            );
        }
    }
    frame.run_command(CommandId::ZoomReset);
}

pub fn send_rows_share_heights_columns() {
    let f = send_cases::fixture("layout-send");
    let (frame, w) = (&f.app.frame, &f.app.w);
    let top: &gtk4::Window = frame.window.upcast_ref();
    for zoom in [100, 150] {
        zoom_to(frame, zoom);
        for least in [false, true] {
            resize(top, least);
            let at = format!("at {zoom} %{}", if least { ", least size" } else { "" });
            assert_band(
                top,
                &[w.key.upcast_ref(), w.browse.upcast_ref()],
                &format!("key {at}"),
            );
            assert_band(
                top,
                &[
                    frame.fingerprint.upcast_ref(),
                    w.sessions.upcast_ref(),
                    w.show_key.upcast_ref(),
                    w.enter_key.upcast_ref(),
                ],
                &format!("fingerprint {at}"),
            );
            assert_near(
                bounds(&w.show_key, top).x(),
                bounds(&w.browse, top).x(),
                &format!("Show Key starts the Browse column {at}"),
            );
            assert_separator(&w.host, &w.port, top, &at);
            {
                let edge = |r: Rect| r.x() + r.width();
                assert_near(
                    edge(bounds(&frame.profiles, top)),
                    edge(bounds(&w.key, top)),
                    &format!("the profile switcher ends the field column {at}"),
                );
            }
            assert_band(
                top,
                &[w.host.upcast_ref(), w.port.upcast_ref()],
                &format!("host {at}"),
            );
            assert_band(
                top,
                &[
                    w.add_files.upcast_ref(),
                    w.add_folder.upcast_ref(),
                    w.remove.upcast_ref(),
                    w.delete.upcast_ref(),
                ],
                &format!("table buttons {at}"),
            );
            assert_band(
                top,
                &[
                    w.test.upcast_ref(),
                    w.send.upcast_ref(),
                    w.cancel.upcast_ref(),
                ],
                &format!("actions {at}"),
            );
            assert_near(
                bounds(&w.send, top).width(),
                bounds(&w.cancel, top).width(),
                &format!("Send and Cancel widths {at}"),
            );
            assert_near(
                bounds(&frame.profiles, top).height(),
                bounds(&w.host, top).height(),
                &format!("profile drop-down height {at}"),
            );
            assert_near(
                bounds(&w.sessions, top).height(),
                bounds(&w.host, top).height(),
                &format!("sessions height {at}"),
            );
            let edge = |r: Rect| r.x() + r.width();
            assert_near(
                bounds(&frame.fingerprint, top).height(),
                bounds(&w.key, top).height(),
                &format!("fingerprint height {at}"),
            );
            let fields: [(&gtk4::Widget, &str); 2] = [
                (w.port.upcast_ref(), "port"),
                (w.sessions.upcast_ref(), "sessions"),
            ];
            for (field, what) in fields {
                assert_near(
                    edge(bounds(field, top)),
                    edge(bounds(&w.key, top)),
                    &format!("the {what} field ends the field column {at}"),
                );
            }
            assert_near(
                bounds(&w.port, top).x(),
                bounds(&w.sessions, top).x(),
                &format!("Port and Sessions in one column {at}"),
            );
            assert_inside(
                top,
                &[
                    frame.profiles.upcast_ref(),
                    w.enter_key.upcast_ref(),
                    w.tabs.upcast_ref(),
                    w.delete.upcast_ref(),
                    w.copy_details.upcast_ref(),
                    w.cancel.upcast_ref(),
                    frame.status.upcast_ref(),
                ],
                &at,
            );
            assert!(
                bounds(&w.table_scroll, top).height() >= qconvoy_gtk::widgets::TABLE_MIN as f32,
                "the table keeps its least height {at}"
            );
        }
    }
    frame.run_command(CommandId::ZoomReset);
}
