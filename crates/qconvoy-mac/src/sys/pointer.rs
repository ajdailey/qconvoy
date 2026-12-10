//! Pointer events posted through the window server, for the display tests
//! only: the `test-input` feature builds this module.

use objc2_app_kit::{NSScreen, NSView};
use objc2_foundation::{NSPoint, NSRect};

use super::{app, mtm};

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventCreateMouseEvent(
        source: *const std::ffi::c_void,
        kind: u32,
        at: NSPoint,
        button: u32,
    ) -> *mut std::ffi::c_void;
    fn CGEventPost(tap: u32, event: *mut std::ffi::c_void);
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(object: *const std::ffi::c_void);
}

/// Moves the pointer to `at` in `view`, y down, through the window
/// server as a mouse does.
pub fn hover(view: &NSView, at: NSPoint) {
    let Some(window) = view.window() else { return };
    let in_window = view.convertPoint_toView(at, None);
    post_move(window.convertPointToScreen(in_window));
}

/// Moves the pointer to a point on some display outside every visible
/// window of the application, tooltips included. Returns false, leaving
/// the pointer where it is, when every candidate falls inside a window.
pub fn park() -> bool {
    let windows: Vec<NSRect> = app()
        .windows()
        .iter()
        .filter(|w| w.isVisible())
        .map(|w| w.frame())
        .collect();
    // Points 10% in from each edge of each screen's visible frame: clear of
    // the menu bar and the Dock, and of the hot corners at the extremes.
    for screen in NSScreen::screens(mtm()).iter() {
        let f = screen.visibleFrame();
        for (fx, fy) in [
            (0.1, 0.1),
            (0.9, 0.1),
            (0.1, 0.9),
            (0.9, 0.9),
            (0.5, 0.1),
            (0.5, 0.9),
        ] {
            let p = NSPoint::new(
                f.origin.x + f.size.width * fx,
                f.origin.y + f.size.height * fy,
            );
            if !windows.iter().any(|r| near(*r, p)) {
                post_move(p);
                return true;
            }
        }
    }
    false
}

/// True when `p` lies in `r` grown by 8 points on every side.
fn near(r: NSRect, p: NSPoint) -> bool {
    const MARGIN: f64 = 8.0;
    p.x >= r.origin.x - MARGIN
        && p.x <= r.origin.x + r.size.width + MARGIN
        && p.y >= r.origin.y - MARGIN
        && p.y <= r.origin.y + r.size.height + MARGIN
}

/// Posts a mouse move to `on_screen`, AppKit screen coordinates (y up from
/// the bottom of the primary display).
fn post_move(on_screen: NSPoint) {
    let top = NSScreen::screens(mtm())
        .firstObject()
        .map_or(0.0, |s| s.frame().size.height);
    let global = NSPoint::new(on_screen.x, top - on_screen.y);
    // SAFETY: a null source, kCGEventMouseMoved (5) with the left button
    // (0), posted at kCGHIDEventTap (0); the event is released once posted.
    unsafe {
        let event = CGEventCreateMouseEvent(std::ptr::null(), 5, global, 0);
        if !event.is_null() {
            CGEventPost(0, event);
            CFRelease(event);
        }
    }
}
