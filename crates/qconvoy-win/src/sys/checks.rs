//! The text of a check box under Dark. The theme that gives the box its dark
//! drawing takes no color for the text and draws it black on some Windows
//! builds and white on others, so this module draws the text again, where
//! Windows drew it, after each paint.

use std::ffi::c_void;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    DRAW_TEXT_FORMAT, DT_CALCRECT, DT_HIDEPREFIX, DT_LEFT, DT_SINGLELINE, DrawTextW, FillRect,
    GetCharWidth32W, HBRUSH, HDC, HFONT, RestoreDC, SaveDC, SelectObject, SetBkMode, SetTextColor,
    TRANSPARENT,
};
use windows::Win32::UI::Controls::{
    BP_CHECKBOX, CBS_UNCHECKEDNORMAL, CloseThemeData, GetThemePartSize, NMCUSTOMDRAW,
    OpenThemeData, TS_DRAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BS_AUTOCHECKBOX, BS_CHECKBOX, BS_TYPEMASK, SendMessageW, UISF_HIDEACCEL, WM_CTLCOLORSTATIC,
    WM_GETFONT, WM_QUERYUISTATE,
};
use windows::core::w;

use super::theme;
use super::window::Hwnd;

/// Whether `button` is a check box whose text [`draw_text`] draws: none is
/// while a Windows contrast theme is on, which has its own colors.
pub(super) fn wants_text(button: Hwnd) -> bool {
    let kind = button.style() & BS_TYPEMASK as u32;
    (kind == BS_CHECKBOX as u32 || kind == BS_AUTOCHECKBOX as u32) && !theme::contrast_theme()
}

/// Draws the text of `button` again at the end of its custom draw, in the
/// color and on the brush that `parent` gives a static control, or in
/// `disabled` while it is disabled. The box and the focus rectangle around the
/// text stay as Windows drew them.
pub(super) fn draw_text(parent: HWND, button: Hwnd, draw: &NMCUSTOMDRAW, disabled: u32) {
    let mut text: Vec<u16> = button.text().encode_utf16().collect();
    if text.is_empty() {
        return;
    }
    let dc = draw.hdc;
    let font = HFONT(button.send(WM_GETFONT, 0, 0) as *mut c_void);
    let cues = u32::try_from(button.send(WM_QUERYUISTATE, 0, 0)).unwrap_or(0);
    let mut format = DT_LEFT | DT_SINGLELINE;
    if cues & UISF_HIDEACCEL != 0 {
        format |= DT_HIDEPREFIX;
    }
    // SAFETY: the custom-draw DC is valid during the notification, and its
    // state is restored before return; the brush belongs to `parent`.
    unsafe {
        let saved = SaveDC(dc);
        SelectObject(dc, font.into());
        if let Some(area) = text_area(button, dc, draw.rc, &mut text, format) {
            let brush = SendMessageW(
                parent,
                WM_CTLCOLORSTATIC,
                Some(WPARAM(dc.0 as usize)),
                Some(LPARAM(button.raw().0 as isize)),
            );
            FillRect(dc, &area, HBRUSH(brush.0 as *mut c_void));
            if !button.enabled() {
                SetTextColor(dc, COLORREF(disabled));
            }
            SetBkMode(dc, TRANSPARENT);
            let mut at = area;
            DrawTextW(dc, &mut text, &mut at, format);
        }
        let _ = RestoreDC(dc, saved);
    }
}

/// Where the theme draws `text` in `rc` with the font in `dc`, measured on
/// Windows at each zoom at 100, 150 and 175 %: half a digit's width after the
/// box, in a line as high as the higher of the two, centered. `None` without
/// a visual style, which draws the text in the parent's color itself.
///
/// # Safety
///
/// `dc` must be a valid device context.
unsafe fn text_area(
    button: Hwnd,
    dc: HDC,
    rc: RECT,
    text: &mut [u16],
    format: DRAW_TEXT_FORMAT,
) -> Option<RECT> {
    // SAFETY: the out parameters live for each call; the theme handle is
    // closed before return.
    let (glyph, digit, size) = unsafe {
        let theme = OpenThemeData(Some(button.raw()), w!("Button"));
        if theme.is_invalid() {
            return None;
        }
        let glyph = GetThemePartSize(
            theme,
            Some(dc),
            BP_CHECKBOX.0,
            CBS_UNCHECKEDNORMAL.0,
            None,
            TS_DRAW,
        );
        let _ = CloseThemeData(theme);
        let mut digit = 0;
        let zero = u32::from(b'0');
        GetCharWidth32W(dc, zero, zero, &mut digit).ok().ok()?;
        let mut size = RECT::default();
        DrawTextW(dc, text, &mut size, format | DT_CALCRECT);
        (glyph.ok()?, digit, size)
    };
    let height = size.bottom.max(glyph.cy);
    let left = rc.left.saturating_add(glyph.cx).saturating_add(digit / 2);
    let top = rc.top + (rc.bottom.saturating_sub(rc.top).saturating_sub(height)) / 2;
    Some(RECT {
        left,
        top,
        right: left.saturating_add(size.right).min(rc.right),
        bottom: top.saturating_add(size.bottom),
    })
}
