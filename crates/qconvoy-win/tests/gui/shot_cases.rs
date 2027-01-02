//! Win32 cases over every window and dialog: every control inside the main
//! window at its size and least size and inside each dialog, the dialog
//! button row in order at the right margin; and, with `QCONVOY_SHOTS`
//! naming a directory, a BMP of each per program, theme and zoom there.

use std::path::{Path, PathBuf};
use std::time::Duration;

use qconvoy_app::catalog;
use qconvoy_app::keymap::CommandId;
use qconvoy_app::prefs::Theme;
use qconvoy_win::frame::{Frame, FrameController};
use qconvoy_win::sys::{Hwnd, Rect, controls, gdi};

use super::harness::*;
use super::layout_cases::rect;

pub const CASES: [(&str, fn()); 1] = [(
    "every_window_and_dialog_keeps_the_layout_rules",
    every_window_and_dialog_keeps_the_layout_rules,
)];

/// The directory `QCONVOY_SHOTS` names, created; `None` without it.
fn shots_dir() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("QCONVOY_SHOTS")?);
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// Writes `window` as a 32-bit top-down BMP named `name` into `dir`.
fn shot(dir: Option<&Path>, window: Hwnd, name: &str) {
    let Some(dir) = dir else { return };
    let Some((w, h, bgra)) = gdi::print_window(window) else {
        println!("  {name}: nothing printed");
        return;
    };
    let size = u32::try_from(54 + bgra.len()).unwrap_or(u32::MAX);
    let mut out = Vec::with_capacity(bgra.len() + 54);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&(-h).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&[0u8; 24]);
    out.extend_from_slice(&bgra);
    let path = dir.join(format!("{name}.bmp"));
    std::fs::write(&path, out).unwrap();
}

/// Asserts that every visible child of `window` lies in its client area.
fn assert_inside(window: Hwnd, what: &str) {
    let (cw, ch) = window.client_size();
    for c in window.children() {
        if !c.visible() {
            continue;
        }
        let r = rect(window, c);
        if r.w == 0 && r.h == 0 {
            continue;
        }
        assert!(
            r.x >= 0 && r.y >= 0 && r.x + r.w <= cw && r.y + r.h <= ch,
            "{what}: {} {:?} at {r:?} outside {cw} x {ch}",
            c.class(),
            c.text()
        );
    }
}

/// The dialog `open` adds to `frame`'s dialogs.
fn open_dialog<C: FrameController>(frame: &Frame<C>, open: impl FnOnce()) -> Hwnd {
    let before: Vec<Hwnd> = frame.dialogs.borrow().clone();
    open();
    let new = || {
        frame
            .dialogs
            .borrow()
            .iter()
            .copied()
            .find(|d| d.exists() && !before.contains(d))
    };
    assert!(
        pump_until(Duration::from_secs(5), || new().is_some()),
        "no dialog"
    );
    drain(frame);
    new().unwrap()
}

/// The button of `dialog` labeled `text`.
fn button(dialog: Hwnd, text: &str) -> Hwnd {
    dialog
        .children()
        .into_iter()
        .find(|c| c.text() == text)
        .unwrap_or_else(|| panic!("no {text}"))
}

/// Asserts the dialog button row: `order` left to right, one top and one
/// height, the last ending at the right margin.
fn assert_buttons(dialog: Hwnd, order: &[&str], pad: i32, what: &str) {
    let rects: Vec<Rect> = order
        .iter()
        .map(|t| rect(dialog, button(dialog, t)))
        .collect();
    for pair in rects.windows(2) {
        assert!(pair[0].x < pair[1].x, "{what}: {order:?} order");
        assert_eq!(pair[0].y, pair[1].y, "{what}: one top");
        assert_eq!(pair[0].h, pair[1].h, "{what}: one height");
    }
    let last = rects.last().unwrap();
    assert_eq!(
        last.x + last.w,
        dialog.client_size().0 - pad,
        "{what}: the row ends at the right margin"
    );
}

/// Checks and shoots one dialog, then closes it.
fn dialog_case(dialog: Hwnd, dir: Option<&Path>, name: &str, buttons: &[&str], pad: i32) {
    assert_inside(dialog, name);
    assert_unique_mnemonics(dialog, name);
    if !buttons.is_empty() {
        assert_buttons(dialog, buttons, pad, name);
    }
    shot(dir, dialog, name);
    dialog.post_close();
    wait_for(|| holds(dialog.exists(), false, &format!("the {name} dialog")));
}

/// Shrinks `frame`'s window to its least size, checks every control is
/// inside it and, below the work area's height, `table` at least
/// `TABLE_ROWS` lines high, shoots it, and restores the size.
fn least_case<C: FrameController>(frame: &Frame<C>, table: Hwnd, dir: Option<&Path>, name: &str) {
    let (window, line) = (frame.window, frame.ui.borrow().m.line);
    let r = window.window_rect();
    window.resize(1, 1);
    drain(frame);
    assert_inside(window, name);
    let t = rect(window, table);
    // The least size is capped to the work area (150 % zoom on a 768 px
    // runner screen); below the cap the table keeps its rows.
    if window.window_rect().h < window.work_area().h {
        assert!(
            t.h >= line * qconvoy_win::layout::TABLE_ROWS,
            "{name}: table {} px high, line {line}",
            t.h
        );
    } else {
        println!(
            "  {name}: least size capped to the work area, table {} px",
            t.h
        );
    }
    shot(dir, window, name);
    window.resize(r.w, r.h);
    drain(frame);
}

fn every_window_and_dialog_keeps_the_layout_rules() {
    let dir = shots_dir();
    let dir = dir.as_deref();
    let close = catalog::CLOSE;
    for (theme, theme_name) in [(Theme::Light, "light"), (Theme::Dark, "dark")] {
        for zoom in [100, 150] {
            let tag = format!("{theme_name}-zoom{zoom}");
            let f = fixture_with(&format!("shots-receive-{tag}"), theme);
            let frame = &f.app.frame;
            frame.set_zoom(zoom);
            drain(frame);
            let pad = frame.ui.borrow().m.pad;
            let at = |w: &str| format!("receive-{w}-{tag}");
            assert_inside(frame.window, &at("main"));
            shot(dir, frame.window, &at("main"));
            least_case(frame, f.app.w.table, dir, &at("main-least"));
            let d = open_dialog(frame, || f.app.run_command(CommandId::SaveProfileAs));
            assert_inside(d, &at("saveas"));
            assert_buttons(d, &[catalog::OK, catalog::CANCEL], pad, &at("saveas"));
            let field = d
                .children()
                .into_iter()
                .find(|c| controls::is_edit(*c))
                .unwrap();
            field.set_text("Layout profile");
            shot(dir, d, &at("saveas"));
            controls::click(button(d, catalog::OK));
            assert!(pump_until(Duration::from_secs(5), || !frame
                .names
                .borrow()
                .is_empty()));
            let d = open_dialog(frame, || f.app.run_command(CommandId::DeleteProfile));
            dialog_case(d, dir, &at("confirm"), &[catalog::YES, catalog::NO], pad);
            for (id, name, row) in [
                (CommandId::ManageProfiles, "manage", vec![close]),
                (
                    CommandId::KeyboardShortcuts,
                    "shortcuts",
                    vec![catalog::DIALOG_COPY, close],
                ),
                (CommandId::CommandPalette, "palette", vec![]),
                (
                    CommandId::About,
                    "about",
                    vec![catalog::LICENSES, catalog::COPY_DETAILS, close],
                ),
                (CommandId::ShowLog, "log", vec![catalog::DIALOG_COPY, close]),
                (
                    CommandId::CommandLineOptions,
                    "cli",
                    vec![catalog::DIALOG_COPY, close],
                ),
            ] {
                let d = open_dialog(frame, || f.app.run_command(id));
                let row: Vec<&str> = row.into_iter().collect();
                // About's extra buttons sit at the left; only the order and
                // Close at the right margin are rules.
                dialog_case(d, dir, &at(name), &row, pad);
            }
            let d = super::check_cases::update_dialog(frame).0;
            dialog_case(d, dir, &at("update"), &[close], pad);
            drop(f);
            let s = send_fixture_with(&format!("shots-send-{tag}"), theme);
            let frame = &s.app.frame;
            frame.set_zoom(zoom);
            drain(frame);
            let at = |w: &str| format!("send-{w}-{tag}");
            assert_inside(frame.window, &at("main"));
            shot(dir, frame.window, &at("main"));
            least_case(frame, s.app.w.table, dir, &at("main-least"));
            let d = open_dialog(frame, || s.app.run_command(CommandId::EnterKey));
            dialog_case(
                d,
                dir,
                &at("enterkey"),
                &[catalog::OK, catalog::CANCEL],
                pad,
            );
            let d = open_dialog(frame, || s.app.run_command(CommandId::ManageProfiles));
            dialog_case(d, dir, &at("manage"), &[close], pad);
            let d = super::check_cases::update_dialog(frame).0;
            dialog_case(d, dir, &at("update"), &[close], pad);
        }
    }
}
