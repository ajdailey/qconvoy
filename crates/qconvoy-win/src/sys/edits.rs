//! Edit control text past the default limit, and edit margins.

use windows::Win32::UI::Controls::{EM_GETMARGINS, EM_SETLIMITTEXT, EM_SETMARGINS};
use windows::Win32::UI::WindowsAndMessaging::{EC_LEFTMARGIN, EC_RIGHTMARGIN};

use super::window::Hwnd;

/// Sets an edit's text after raising its limit to the text's length. An edit
/// starts with a 32,767-character limit; create one empty and set long text
/// through this, never through `CreateWindowExW`.
pub fn set_long_text(edit: Hwnd, text: &str) {
    let len = text.encode_utf16().count();
    edit.send(EM_SETLIMITTEXT, len.max(1), 0);
    edit.set_text(text);
}

/// Sets both margins of an edit to 0, as every font change leaves them.
/// `WM_SETFONT` derives margins from the font only on an edit wide enough
/// for them, so a font set after layout (a zoom) would otherwise move the
/// text against the same font set at creation on the 10 px edit.
pub fn zero_margins(edit: Hwnd) {
    edit.send(EM_SETMARGINS, (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize, 0);
}

/// An edit's left and right margins in pixels.
pub fn margins(edit: Hwnd) -> (u16, u16) {
    let m = edit.send(EM_GETMARGINS, 0, 0) as usize;
    ((m & 0xffff) as u16, ((m >> 16) & 0xffff) as u16)
}
