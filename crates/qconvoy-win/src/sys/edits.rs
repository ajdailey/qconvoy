//! Edit control text past the default limit, appends that keep the view,
//! and edit margins.

use windows::Win32::UI::Controls::{
    EM_GETFIRSTVISIBLELINE, EM_GETMARGINS, EM_GETSEL, EM_LINESCROLL, EM_REPLACESEL,
    EM_SETLIMITTEXT, EM_SETMARGINS, EM_SETSEL,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EC_LEFTMARGIN, EC_RIGHTMARGIN, WM_GETTEXTLENGTH, WM_SETREDRAW,
};

use super::window::Hwnd;

/// Sets an edit's text after raising its limit to the text's length. An edit
/// starts with a 32,767-character limit; create one empty and set long text
/// through this, never through `CreateWindowExW`.
///
/// Call it after the dialog is laid out, themed and shown: a word-wrapping
/// edit wraps all of its text again on each resize and theme change.
pub fn set_long_text(edit: Hwnd, text: &str) {
    set_limit(edit, text.encode_utf16().count());
    edit.set_text(text);
}

/// Raises an edit's limit to `len` UTF-16 units, at least 1.
pub fn set_limit(edit: Hwnd, len: usize) {
    edit.send(EM_SETLIMITTEXT, len.max(1), 0);
}

/// Appends `text` to an edit and keeps its selection and its top line; the
/// edit repaints once, after the append. The limit must leave room for
/// `text`. A word-wrapping edit wraps only the appended lines.
pub fn append(edit: Hwnd, text: &str) {
    let top = edit.send(EM_GETFIRSTVISIBLELINE, 0, 0);
    let mut start = 0u32;
    let mut end = 0u32;
    edit.send(
        EM_GETSEL,
        std::ptr::from_mut(&mut start) as usize,
        std::ptr::from_mut(&mut end) as isize,
    );
    let len = edit.send(WM_GETTEXTLENGTH, 0, 0);
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    edit.send(WM_SETREDRAW, 0, 0);
    edit.send(EM_SETSEL, usize::try_from(len).unwrap_or(0), len);
    edit.send(EM_REPLACESEL, 0, wide.as_ptr() as isize);
    edit.send(EM_SETSEL, start as usize, end as isize);
    let moved = edit.send(EM_GETFIRSTVISIBLELINE, 0, 0);
    edit.send(EM_LINESCROLL, 0, top.saturating_sub(moved));
    edit.send(WM_SETREDRAW, 1, 0);
    edit.redraw();
}

/// The index of an edit's top visible line.
pub fn top_line(edit: Hwnd) -> isize {
    edit.send(EM_GETFIRSTVISIBLELINE, 0, 0)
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
