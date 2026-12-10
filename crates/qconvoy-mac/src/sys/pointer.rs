//! Pointer events posted through the window server, for the display tests
//! only: the `test-input` feature builds this module.

use objc2_app_kit::{NSScreen, NSView};
use objc2_foundation::NSPoint;

use super::mtm;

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
    let on_screen = window.convertPointToScreen(in_window);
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
