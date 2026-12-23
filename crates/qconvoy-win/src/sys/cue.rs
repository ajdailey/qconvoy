//! An edit's cue text in a set color. The edit's own cue (`EM_SETCUEBANNER`)
//! is one gray under every theme, `DarkMode_CFD` included, which reads about
//! 2:1 on the Dark field (measured on Windows 11 26300), takes no
//! `WM_CTLCOLOREDIT` color, and is not drawn in a read-only edit (measured on
//! the Windows runners and on Windows 11). The subclass paints an empty edit
//! itself: the parent's `WM_CTLCOLOR*` brush, then the cue at the formatting
//! rectangle in the edit's font.

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, DT_NOPREFIX, DT_SINGLELINE, DT_TOP, DrawTextW, EndPaint, FillRect, HBRUSH, HDC,
    HFONT, HGDIOBJ, InvalidateRect, PAINTSTRUCT, SelectObject, SetBkMode, SetTextColor,
    TRANSPARENT,
};
use windows::Win32::UI::Controls::{EM_GETCUEBANNER, EM_GETRECT, EM_REPLACESEL, EM_UNDO};
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    ES_READONLY, GWL_STYLE, GetClientRect, GetParent, GetWindowLongPtrW, GetWindowTextLengthW,
    SendMessageW, WM_CHAR, WM_CLEAR, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_CUT, WM_GETFONT,
    WM_KEYDOWN, WM_PAINT, WM_PASTE, WM_PRINTCLIENT, WM_SETTEXT, WM_UNDO,
};

use super::window::Hwnd;

const CUE_ID: usize = 0x5148;
/// The longest cue read back, in UTF-16 units: the staging default holds a
/// path.
const MAX_CUE: usize = 1024;

/// Draws `edit`'s cue text in `rgb` (`0x00BBGGRR`); a second call
/// replaces the color.
pub fn set_cue_color(edit: Hwnd, rgb: u32) {
    // SAFETY: the subclass data is a color, not a pointer.
    unsafe {
        let _ = SetWindowSubclass(edit.raw(), Some(cue_proc), CUE_ID, rgb as usize);
    }
    edit.invalidate();
}

unsafe extern "system" fn cue_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    if msg == WM_PAINT || msg == WM_PRINTCLIENT {
        let cue = cue_text(hwnd);
        // SAFETY: GetWindowTextLengthW accepts any handle.
        let empty = unsafe { GetWindowTextLengthW(hwnd) } == 0;
        if empty && !cue.is_empty() {
            let rgb = u32::try_from(data & 0x00ff_ffff).unwrap_or(0);
            if msg == WM_PRINTCLIENT {
                draw(hwnd, HDC(wparam.0 as *mut _), rgb, &cue);
            } else {
                let mut ps = PAINTSTRUCT::default();
                // SAFETY: BeginPaint hides the caret and EndPaint shows it.
                unsafe {
                    let dc = BeginPaint(hwnd, &mut ps);
                    draw(hwnd, dc, rgb, &cue);
                    let _ = EndPaint(hwnd, &ps);
                }
            }
            return LRESULT(0);
        }
    }
    // SAFETY: the subclass contract.
    let reply = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
    // An edit that gains its first character or loses its last may draw
    // only the change, leaving the cue or its field behind: repaint it.
    if [
        WM_CHAR,
        WM_KEYDOWN,
        WM_SETTEXT,
        WM_PASTE,
        WM_CUT,
        WM_CLEAR,
        WM_UNDO,
        EM_REPLACESEL,
        EM_UNDO,
    ]
    .contains(&msg)
    {
        // SAFETY: both calls accept any handle.
        unsafe {
            if GetWindowTextLengthW(hwnd) <= 1 {
                let _ = InvalidateRect(Some(hwnd), None, true);
            }
        }
    }
    reply
}

/// `edit`'s cue text; empty without one.
pub fn text(edit: Hwnd) -> String {
    String::from_utf16_lossy(&cue_text(edit.raw()))
}

/// The edit's cue text, UTF-16 without the terminator; empty without one.
fn cue_text(hwnd: HWND) -> Vec<u16> {
    let mut buf = [0u16; MAX_CUE];
    // SAFETY: the buffer holds MAX_CUE characters, the size passed.
    let ok = unsafe {
        SendMessageW(
            hwnd,
            EM_GETCUEBANNER,
            Some(WPARAM(buf.as_mut_ptr() as usize)),
            Some(LPARAM(MAX_CUE as isize)),
        )
    };
    if ok.0 == 0 {
        return Vec::new();
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(MAX_CUE);
    buf[..len].to_vec()
}

/// Fills the client area with the brush the parent gives the edit and draws
/// `cue` in `rgb` at the formatting rectangle.
fn draw(hwnd: HWND, dc: HDC, rgb: u32, cue: &[u16]) {
    // SAFETY: the DC is the caller's for this paint; the font is restored.
    unsafe {
        // A read-only or disabled edit asks for the static colors.
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let kind = if style & ES_READONLY as u32 != 0 || !IsWindowEnabled(hwnd).as_bool() {
            WM_CTLCOLORSTATIC
        } else {
            WM_CTLCOLOREDIT
        };
        let parent = GetParent(hwnd).unwrap_or_default();
        let brush = SendMessageW(
            parent,
            kind,
            Some(WPARAM(dc.0 as usize)),
            Some(LPARAM(hwnd.0 as isize)),
        );
        let mut client = RECT::default();
        let _ = GetClientRect(hwnd, &mut client);
        if brush.0 != 0 {
            FillRect(dc, &client, HBRUSH(brush.0 as *mut _));
        }
        let mut text = client;
        SendMessageW(
            hwnd,
            EM_GETRECT,
            None,
            Some(LPARAM(std::ptr::from_mut(&mut text) as isize)),
        );
        let font = SendMessageW(hwnd, WM_GETFONT, None, None);
        let old = SelectObject(dc, HGDIOBJ(HFONT(font.0 as *mut _).0));
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(rgb));
        let mut cue = cue.to_vec();
        DrawTextW(
            dc,
            &mut cue,
            &mut text,
            DT_SINGLELINE | DT_NOPREFIX | DT_TOP,
        );
        SelectObject(dc, old);
    }
}
