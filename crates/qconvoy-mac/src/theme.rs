//! Light, Dark and System at run time: the application's appearance. Light
//! and Dark name AppKit's Aqua and Dark Aqua; System clears it, so the
//! program follows a system switch while running. Every view redraws
//! itself; the frame redraws what is not a template image (the connection
//! dot) when its content view's effective appearance changes.

use objc2_app_kit::NSApplication;
use qconvoy_app::prefs::Theme;

use crate::sys;

/// Applies `theme` to every window of the program.
pub fn apply(theme: Theme) {
    let dark = match theme {
        Theme::Light => Some(false),
        Theme::Dark => Some(true),
        Theme::System => None,
    };
    NSApplication::sharedApplication(sys::mtm()).setAppearance(sys::appearance(dark).as_deref());
}
