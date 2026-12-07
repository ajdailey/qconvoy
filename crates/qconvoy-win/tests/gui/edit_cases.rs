//! Edit margins across a zoom and a theme switch, in both programs.

use std::time::Duration;

use qconvoy_app::keymap::CommandId;
use qconvoy_win::frame::{Frame, FrameController};
use qconvoy_win::sys::{Hwnd, controls, edits};

use super::harness::*;

pub const CASES: [(&str, fn()); 1] = [(
    "edit_margins_return_after_a_zoom_and_a_theme_switch",
    edit_margins_return_after_a_zoom_and_a_theme_switch,
)];

fn margins<C: FrameController>(frame: &Frame<C>) -> Vec<(Hwnd, (u16, u16))> {
    frame
        .controls
        .borrow()
        .iter()
        .copied()
        .filter(|c| controls::is_edit(*c))
        .map(|c| (c, edits::margins(c)))
        .collect()
}

/// After Zoom In, Zoom In and Reset Zoom, then Dark and Light, every edit of
/// both programs has the margins it had at start, read with `EM_GETMARGINS`.
fn edit_margins_return_after_a_zoom_and_a_theme_switch() {
    let commands = [
        CommandId::ZoomIn,
        CommandId::ZoomIn,
        CommandId::ZoomReset,
        CommandId::ThemeDark,
        CommandId::ThemeLight,
    ];
    let f = fixture("margins-receive");
    let start = margins(&f.app.frame);
    assert!(!start.is_empty(), "Receive has edits");
    for id in commands {
        f.app.run_command(id);
        pump(Duration::from_millis(20));
    }
    assert_eq!(margins(&f.app.frame), start, "Receive");
    let s = send_fixture("margins-send");
    let start = margins(&s.app.frame);
    assert!(!start.is_empty(), "Send has edits");
    for id in commands {
        s.app.run_command(id);
        pump(Duration::from_millis(20));
    }
    assert_eq!(margins(&s.app.frame), start, "Send");
}
