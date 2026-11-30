//! The keyboard focus after a render disables the control holding it.
//! Windows clears the focus when `EnableWindow` disables the focused
//! window, which leaves Tab and Shift+Tab with no control to move from.

use std::cell::Cell;

use crate::sys::{Hwnd, window};

const WS_VISIBLE: u32 = 0x1000_0000;

/// One window's focus handoff, held until its control is enabled.
#[derive(Default)]
pub struct Handoff(Cell<Option<(Hwnd, Hwnd)>>);

impl Handoff {
    /// Runs after a render that began with the focus on `before`. When the
    /// render disabled `before`, the focus moves to `takeover` where that is
    /// enabled, else to the next Tab stop after `before`, and on to
    /// `takeover` at the first later render that enables it while the focus
    /// has not moved.
    pub fn settle(&self, before: Hwnd, takeover: Hwnd) {
        if let Some((to, at)) = self.0.take()
            && Hwnd::focused() == at
        {
            if usable(to) {
                to.focus();
                return;
            }
            self.0.set(Some((to, at)));
        }
        if before.is_none() || !before.exists() || before.enabled() {
            return;
        }
        let now = Hwnd::focused();
        if !now.is_none() && now != before {
            return;
        }
        if usable(takeover) {
            takeover.focus();
            return;
        }
        let next = window::next_tab_stop(before.root(), before);
        if !next.is_none() {
            next.focus();
        }
        if !takeover.is_none() {
            self.0.set(Some((takeover, Hwnd::focused())));
        }
    }
}

/// True for a control that can take the focus. Reads the control's own
/// visible style, so a control of a hidden window counts.
fn usable(h: Hwnd) -> bool {
    !h.is_none() && h.exists() && h.enabled() && h.style() & WS_VISIBLE != 0
}
