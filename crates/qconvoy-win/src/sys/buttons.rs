//! Buttons: the icon a push button shows, and the text that
//! `DarkMode_Explorer` draws in the wrong color under Dark. It draws a
//! disabled push button's almost as bright as an enabled one's (`#cccccc`
//! against white, measured on the Windows runners), and a check box's black on
//! some Windows builds (`checks`). A subclass on the top-level window draws that
//! text again after the theme draws the button; the icon keeps the theme's
//! disabled drawing.

use std::ffi::c_void;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BITMAP, DT_CALCRECT, DT_HIDEPREFIX, DT_LEFT, DT_SINGLELINE, DT_VCENTER, DeleteObject,
    DrawTextW, GetObjectW, HFONT, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::Controls::{
    BP_PUSHBUTTON, CDDS_POSTPAINT, CDDS_PREPAINT, CDRF_DODEFAULT, CDRF_NOTIFYPOSTPAINT,
    CloseThemeData, DrawThemeBackground, NM_CUSTOMDRAW, NMCUSTOMDRAW, NMHDR, OpenThemeData,
    PBS_DISABLED,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    BM_GETIMAGE, BS_ICON, BS_TYPEMASK, GetIconInfo, HICON, ICONINFO, IMAGE_ICON, UIS_CLEAR,
    UIS_SET, UISF_HIDEACCEL, UISF_HIDEFOCUS, WM_GETFONT, WM_NOTIFY, WM_UPDATEUISTATE,
};
use windows::core::w;

use super::checks;
use super::window::Hwnd;

const DIM_ID: usize = 0x5146;
const BS_PUSHBUTTON: u32 = 0x0;
const BS_DEFPUSHBUTTON: u32 = 0x1;

/// The width and height of the icon `button` shows; `None` without one.
pub fn button_icon_size(button: Hwnd) -> Option<(i32, i32)> {
    let raw = button.send(BM_GETIMAGE, IMAGE_ICON.0 as usize, 0);
    if raw == 0 {
        return None;
    }
    let icon = HICON(raw as *mut c_void);
    let mut info = ICONINFO::default();
    // SAFETY: the button owns the icon for the call; GetIconInfo copies its
    // bitmaps, which are read and deleted here.
    unsafe {
        GetIconInfo(icon, &mut info).ok()?;
        let mut bm = BITMAP::default();
        let size = i32::try_from(std::mem::size_of::<BITMAP>()).unwrap_or(0);
        let read = GetObjectW(info.hbmColor.into(), size, Some((&raw mut bm).cast()));
        let _ = DeleteObject(info.hbmColor.into());
        let _ = DeleteObject(info.hbmMask.into());
        (read != 0).then_some((bm.bmWidth, bm.bmHeight))
    }
}

/// Shows or hides the mnemonic underline and the focus rectangle of `control`,
/// as the first key press in its window does.
pub fn show_keyboard_cues(control: Hwnd, show: bool) {
    let action = if show { UIS_CLEAR } else { UIS_SET };
    let cues = (UISF_HIDEACCEL | UISF_HIDEFOCUS) << 16 | action;
    control.send(WM_UPDATEUISTATE, cues as usize, 0);
}

/// Draws the text of `window`'s disabled push buttons and check boxes in
/// `rgb`, and of its enabled check boxes in the color `window` gives a static
/// control; with none, every text as the theme does.
pub fn set_dark_text(window: Hwnd, rgb: Option<u32>) {
    // SAFETY: the subclass data is a color, not a pointer.
    unsafe {
        match rgb {
            Some(c) => {
                let _ = SetWindowSubclass(window.raw(), Some(dim_proc), DIM_ID, c as usize);
            }
            None => {
                let _ = RemoveWindowSubclass(window.raw(), Some(dim_proc), DIM_ID);
            }
        }
    }
}

unsafe extern "system" fn dim_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    if msg == WM_NOTIFY && lparam.0 != 0 {
        // SAFETY: WM_NOTIFY's lparam points at an NMHDR for the call; a
        // button's NM_CUSTOMDRAW carries an NMCUSTOMDRAW.
        unsafe {
            let hdr = &*(lparam.0 as *const NMHDR);
            let button = Hwnd::of(hdr.hwndFrom);
            if hdr.code == NM_CUSTOMDRAW && button.class().eq_ignore_ascii_case("Button") {
                let push = disabled_push_button(button);
                if push || checks::wants_text(button) {
                    let draw = &*(lparam.0 as *const NMCUSTOMDRAW);
                    if draw.dwDrawStage == CDDS_PREPAINT {
                        return LRESULT(CDRF_NOTIFYPOSTPAINT as isize);
                    }
                    if draw.dwDrawStage == CDDS_POSTPAINT {
                        let rgb = u32::try_from(data & 0x00ff_ffff).unwrap_or(0);
                        if push {
                            dim_text(button, draw.hdc, draw.rc, rgb);
                        } else {
                            checks::draw_text(hwnd, button, draw, rgb);
                        }
                        return LRESULT(CDRF_DODEFAULT as isize);
                    }
                }
            }
        }
    }
    // SAFETY: the subclass contract.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

/// Whether `button` is a disabled push button that shows its text. An
/// icon-only button's text is its accessible name, not drawn.
fn disabled_push_button(button: Hwnd) -> bool {
    let style = button.style();
    matches!(style & BS_TYPEMASK as u32, BS_PUSHBUTTON | BS_DEFPUSHBUTTON)
        && style & BS_ICON as u32 == 0
        && !button.enabled()
}

/// Repaints `button`'s text in `rgb` where the theme drew it: the icon and
/// the text are centered together in `rc`, the icon first.
fn dim_text(button: Hwnd, dc: windows::Win32::Graphics::Gdi::HDC, rc: RECT, rgb: u32) {
    let text: Vec<u16> = button.text().encode_utf16().collect();
    if text.is_empty() {
        return;
    }
    let icon_w = button_icon_size(button).map_or(0, |(w, _)| w);
    let font = HFONT(button.send(WM_GETFONT, 0, 0) as *mut c_void);
    // SAFETY: the custom-draw DC is valid during the notification; the old
    // font is selected back and the theme handle closed before return.
    unsafe {
        let old = SelectObject(dc, font.into());
        let mut measure = text.clone();
        let mut size = RECT::default();
        DrawTextW(
            dc,
            &mut measure,
            &mut size,
            DT_CALCRECT | DT_SINGLELINE | DT_HIDEPREFIX,
        );
        let text_w = size.right.saturating_sub(size.left);
        let left = rc.left
            + (rc.right.saturating_sub(rc.left) - icon_w.saturating_add(text_w)) / 2
            + icon_w;
        let mut area = RECT {
            left,
            top: rc.top.saturating_add(3),
            right: left
                .saturating_add(text_w)
                .saturating_add(1)
                .min(rc.right.saturating_sub(3)),
            bottom: rc.bottom.saturating_sub(3),
        };
        let theme = OpenThemeData(Some(button.raw()), w!("Button"));
        if !theme.is_invalid() {
            let _ =
                DrawThemeBackground(theme, dc, BP_PUSHBUTTON.0, PBS_DISABLED.0, &rc, Some(&area));
            let _ = CloseThemeData(theme);
        }
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(rgb));
        let mut shown = text;
        DrawTextW(
            dc,
            &mut shown,
            &mut area,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_HIDEPREFIX,
        );
        SelectObject(dc, old);
    }
}
