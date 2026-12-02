//! Showing the main window: its first size and layout, its growth to the
//! least size, and the activation that brings it forward.

use objc2_foundation::{NSPoint, NSRect, NSSize};
use qconvoy_app::prefs::WindowSize;

use super::{Frame, FrameController};
use crate::sys;

impl<C: FrameController> Frame<C> {
    /// The window as the main window of `program`, sized `size` when the
    /// settings hold one, laid out, centered and shown. The layout runs
    /// here: at the default size no resize reaches the content view after
    /// the program installs its layout.
    pub fn show(&self, size: Option<WindowSize>) {
        if let Some(s) = size {
            let s = s.clamped();
            self.window
                .setContentSize(NSSize::new(f64::from(s.width), f64::from(s.height)));
        }
        self.layout();
        self.window.center();
        self.window.makeKeyAndOrderFront(None);
        self.indicator.redraw(sys::app_is_dark());
    }

    /// Activates the program with this window key and in front.
    pub fn bring_forward(&self) {
        sys::activate();
        self.window.makeKeyAndOrderFront(None);
    }

    /// Grows the window to its least content size, keeping its top left on
    /// the screen; the resize lays it out.
    pub(super) fn grow_to_least(&self) {
        let least = self.window.contentMinSize();
        let size = self.content.frame().size;
        if size.width >= least.width && size.height >= least.height {
            return;
        }
        let want = NSSize::new(size.width.max(least.width), size.height.max(least.height));
        let frame = self.window.frame();
        let mut grown = self
            .window
            .frameRectForContentRect(NSRect::new(NSPoint::new(0.0, 0.0), want));
        grown.origin.x = frame.origin.x;
        grown.origin.y = frame.origin.y + frame.size.height - grown.size.height;
        if let Some(screen) = self.window.screen() {
            grown = self
                .window
                .constrainFrameRect_toScreen(grown, Some(&screen));
        }
        self.window.setFrame_display(grown, true);
    }
}
