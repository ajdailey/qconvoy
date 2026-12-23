//! Dark drawing where Windows has no dark control theme: a list view
//! header's text through its custom draw, and the tab control's strip
//! painted in place of the control's own. Also the windows a theme switch
//! reaches besides the children (owned tooltips, a combo box's list), the
//! `WM_SETTINGCHANGE` tests send, and the pixel read the tests use.

use std::ffi::c_void;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, CreateCompatibleDC, CreateDIBSection,
    CreateSolidBrush, DIB_RGB_COLORS, DT_CENTER, DT_HIDEPREFIX, DT_SINGLELINE, DT_VCENTER,
    DeleteDC, DeleteObject, DrawFocusRect, DrawTextW, EndPaint, FillRect, FrameRect, GetWindowDC,
    HBRUSH, HDC, HGDIOBJ, PAINTSTRUCT, ReleaseDC, SelectObject, SetBkMode, SetTextColor,
    TRANSPARENT,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Shell::{
    DefSubclassProc, GetWindowSubclass, RemoveWindowSubclass, SetWindowSubclass,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PWSTR, w};

use super::window::Hwnd;

const HEADER_ID: usize = 0x5144;
const TABS_ID: usize = 0x5145;
const EDGE_ID: usize = 0x5147;

/// Draws a multi-line edit's border in `rgb` over the theme's, or leaves the
/// theme's with none. `DarkMode_Explorer`, which gives the edit dark scroll
/// bars, draws its border near white.
pub fn set_edit_border(edit: Hwnd, rgb: Option<u32>) {
    // SAFETY: the subclass data is a color, not a pointer.
    unsafe {
        match rgb {
            Some(c) => {
                let _ = SetWindowSubclass(edit.raw(), Some(edge_proc), EDGE_ID, c as usize);
            }
            None => {
                let _ = RemoveWindowSubclass(edit.raw(), Some(edge_proc), EDGE_ID);
            }
        }
    }
}

unsafe extern "system" fn edge_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: the subclass contract.
    let reply = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
    if msg == WM_NCPAINT || (msg == WM_PRINT && lparam.0 & PRF_NONCLIENT as isize != 0) {
        let rgb = u32::try_from(data & 0x00ff_ffff).unwrap_or(0);
        let mut r = RECT::default();
        // SAFETY: the window DC is released below; the brush is deleted.
        unsafe {
            let _ = GetWindowRect(hwnd, &mut r);
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            let dc = if msg == WM_PRINT {
                HDC(wparam.0 as *mut c_void)
            } else {
                GetWindowDC(Some(hwnd))
            };
            let brush = CreateSolidBrush(COLORREF(rgb));
            for inset in 0..2 {
                let edge = RECT {
                    left: inset,
                    top: inset,
                    right: w - inset,
                    bottom: h - inset,
                };
                FrameRect(dc, &edge, brush);
            }
            let _ = DeleteObject(brush.into());
            if msg != WM_PRINT {
                ReleaseDC(Some(hwnd), dc);
            }
        }
    }
    reply
}

/// Gives a list view's header text `rgb`, or the theme's text with none.
pub fn set_header_text(table: Hwnd, rgb: Option<u32>) {
    // SAFETY: the subclass data is a color, not a pointer.
    unsafe {
        match rgb {
            Some(c) => {
                let _ = SetWindowSubclass(table.raw(), Some(header_proc), HEADER_ID, c as usize);
            }
            None => {
                let _ = RemoveWindowSubclass(table.raw(), Some(header_proc), HEADER_ID);
            }
        }
    }
    super::controls::header(table).invalidate();
}

/// True when a list view's header text has a set color.
pub fn header_text_set(table: Hwnd) -> bool {
    let mut data = 0usize;
    // SAFETY: data is a valid out pointer.
    unsafe { GetWindowSubclass(table.raw(), Some(header_proc), HEADER_ID, Some(&mut data)) }
        .as_bool()
}

unsafe extern "system" fn header_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    if msg == WM_NOTIFY && lparam.0 != 0 {
        // SAFETY: WM_NOTIFY's lparam points at an NMHDR for the call; a
        // header's NM_CUSTOMDRAW carries an NMCUSTOMDRAW.
        unsafe {
            let hdr = &*(lparam.0 as *const NMHDR);
            let header = super::controls::header(Hwnd::of(hwnd));
            if hdr.code == NM_CUSTOMDRAW && Hwnd::of(hdr.hwndFrom) == header {
                let draw = &*(lparam.0 as *const NMCUSTOMDRAW);
                if draw.dwDrawStage == CDDS_PREPAINT {
                    return LRESULT(CDRF_NOTIFYITEMDRAW as isize);
                }
                if draw.dwDrawStage == CDDS_ITEMPREPAINT {
                    let rgb = u32::try_from(data & 0x00ff_ffff).unwrap_or(0);
                    SetTextColor(draw.hdc, COLORREF(rgb));
                    return LRESULT(CDRF_DODEFAULT as isize);
                }
            }
        }
    }
    // SAFETY: the subclass contract.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

/// The colors of a tab strip painted in place of the control's own.
#[derive(Debug, PartialEq, Eq)]
pub struct TabColors {
    /// Behind the tabs.
    pub back: u32,
    /// An unselected tab.
    pub tab: u32,
    /// The selected tab.
    pub selected: u32,
    /// Tab text.
    pub text: u32,
    /// Tab outlines.
    pub line: u32,
}

/// Paints a tab control's strip in `colors`, or returns it to the
/// control's own drawing with none.
pub fn set_tab_colors(tabs: Hwnd, colors: Option<&'static TabColors>) {
    // SAFETY: the subclass data points at a static.
    unsafe {
        match colors {
            Some(c) => {
                let data = std::ptr::from_ref(c) as usize;
                let _ = SetWindowSubclass(tabs.raw(), Some(tabs_proc), TABS_ID, data);
            }
            None => {
                let _ = RemoveWindowSubclass(tabs.raw(), Some(tabs_proc), TABS_ID);
            }
        }
    }
    tabs.invalidate();
}

unsafe extern "system" fn tabs_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: set_tab_colors stored a pointer to a static TabColors.
    let colors = unsafe { &*(data as *const TabColors) };
    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT if wparam.0 == 0 => {
            let mut ps = PAINTSTRUCT::default();
            // SAFETY: BeginPaint and EndPaint pair on this window.
            unsafe {
                let dc = BeginPaint(hwnd, &mut ps);
                paint_tabs(Hwnd::of(hwnd), dc, colors);
                let _ = EndPaint(hwnd, &ps);
            }
            return LRESULT(0);
        }
        WM_PAINT | WM_PRINTCLIENT => {
            paint_tabs(Hwnd::of(hwnd), HDC(wparam.0 as *mut c_void), colors);
            return LRESULT(0);
        }
        _ => {}
    }
    // SAFETY: the subclass contract.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

fn fill(dc: HDC, r: &RECT, rgb: u32) {
    // SAFETY: the brush is deleted after the fill; the DC is the caller's.
    unsafe {
        let brush = CreateSolidBrush(COLORREF(rgb));
        FillRect(dc, r, brush);
        let _ = DeleteObject(brush.into());
    }
}

fn outline(dc: HDC, r: &RECT, rgb: u32) {
    // SAFETY: as fill.
    unsafe {
        let brush: HBRUSH = CreateSolidBrush(COLORREF(rgb));
        FrameRect(dc, r, brush);
        let _ = DeleteObject(brush.into());
    }
}

fn paint_tabs(tabs: Hwnd, dc: HDC, c: &TabColors) {
    let mut client = RECT::default();
    // SAFETY: client is a valid out pointer.
    let _ = unsafe { GetClientRect(tabs.raw(), &mut client) };
    fill(dc, &client, c.back);
    let n = usize::try_from(tabs.send(TCM_GETITEMCOUNT, 0, 0)).unwrap_or(0);
    let selected = usize::try_from(tabs.send(TCM_GETCURSEL, 0, 0)).ok();
    let font = tabs.send(WM_GETFONT, 0, 0);
    // SAFETY: the font is the control's own; the old one is put back.
    let old = unsafe { SelectObject(dc, HGDIOBJ(font as *mut c_void)) };
    // SAFETY: the DC is the paint's.
    unsafe {
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(c.text));
    }
    let mut strip_bottom = client.top;
    for i in 0..n {
        let mut r = RECT::default();
        if tabs.send(TCM_GETITEMRECT, i, std::ptr::from_mut(&mut r) as isize) == 0 {
            continue;
        }
        let on = selected == Some(i);
        if on {
            r.top = r.top.saturating_sub(2);
            r.left = r.left.saturating_sub(2);
            r.right = r.right.saturating_add(2);
        }
        strip_bottom = strip_bottom.max(r.bottom);
        fill(dc, &r, if on { c.selected } else { c.tab });
        outline(dc, &r, c.line);
        let mut text = [0u16; 128];
        let mut item = TCITEMW {
            mask: TCIF_TEXT,
            pszText: PWSTR(text.as_mut_ptr()),
            cchTextMax: 127,
            ..Default::default()
        };
        tabs.send(TCM_GETITEMW, i, std::ptr::from_mut(&mut item) as isize);
        let len = text.iter().position(|u| *u == 0).unwrap_or(0);
        if let Some(t) = text.get_mut(..len) {
            // SAFETY: the text and rectangle live for the call.
            unsafe {
                DrawTextW(
                    dc,
                    t,
                    &mut r,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_HIDEPREFIX,
                )
            };
        }
        if on && Hwnd::focused() == tabs {
            let mut f = r;
            f.left = f.left.saturating_add(3);
            f.top = f.top.saturating_add(3);
            f.right = f.right.saturating_sub(3);
            f.bottom = f.bottom.saturating_sub(3);
            // SAFETY: the DC is the paint's.
            let _ = unsafe { DrawFocusRect(dc, &f) };
        }
    }
    let line = RECT {
        top: strip_bottom.saturating_sub(1),
        bottom: strip_bottom,
        ..client
    };
    fill(dc, &line, c.line);
    // SAFETY: restores the DC's font.
    unsafe { SelectObject(dc, old) };
}

/// True while a tab control's strip is painted in set colors.
pub fn tab_colors_set(tabs: Hwnd) -> bool {
    let mut data = 0usize;
    // SAFETY: data is a valid out pointer.
    unsafe { GetWindowSubclass(tabs.raw(), Some(tabs_proc), TABS_ID, Some(&mut data)) }.as_bool()
}

/// The tooltip windows this thread made that `owner` owns.
pub fn owned_tooltips(owner: Hwnd) -> Vec<Hwnd> {
    struct Find {
        owner: Hwnd,
        found: Vec<Hwnd>,
    }
    unsafe extern "system" fn each(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: lparam is the Find the caller holds for the enumeration.
        let find = unsafe { &mut *(lparam.0 as *mut Find) };
        let h = Hwnd::of(hwnd);
        if h.owner() == find.owner && h.class().eq_ignore_ascii_case("tooltips_class32") {
            find.found.push(h);
        }
        BOOL(1)
    }
    let mut find = Find {
        owner,
        found: Vec::new(),
    };
    // SAFETY: the callback runs during the call, and find outlives it.
    unsafe {
        let _ = EnumThreadWindows(
            GetCurrentThreadId(),
            Some(each),
            LPARAM(std::ptr::from_mut(&mut find) as isize),
        );
    }
    find.found
}

/// The drop-down list of a combo box.
pub fn combo_list(combo: Hwnd) -> Hwnd {
    let mut info = COMBOBOXINFO {
        cbSize: u32::try_from(std::mem::size_of::<COMBOBOXINFO>()).unwrap_or(0),
        ..Default::default()
    };
    // SAFETY: info is a valid out struct with its size set.
    let ok = unsafe { GetComboBoxInfo(combo.raw(), &mut info) }.is_ok();
    if ok {
        Hwnd::of(info.hwndList)
    } else {
        Hwnd::NONE
    }
}

/// Sends `WM_SETTINGCHANGE` for `ImmersiveColorSet`, as Windows does after
/// the app mode changes; tests simulate the change through it.
pub fn send_color_set_change(hwnd: Hwnd) {
    let area = w!("ImmersiveColorSet");
    hwnd.send(WM_SETTINGCHANGE, 0, area.as_ptr() as isize);
}

/// The mean luminance, 0 to 1, of `control`'s client area inside a 3 px
/// inset, as `WM_PRINTCLIENT` draws it; `None` when the area is empty or
/// the bitmap fails. The bitmap starts mid-gray, so a control that draws
/// nothing reads 0.5.
pub fn luminance(control: Hwnd) -> Option<f64> {
    let (width, pixels) = client_pixels(control)?;
    let h = pixels.len() / width;
    let inside = |v: usize, max: usize| v >= 3 && v + 3 < max;
    let mut sum = 0f64;
    let mut count = 0f64;
    for (i, p) in pixels.iter().enumerate() {
        if inside(i % width, width) && inside(i / width, h) {
            let r = f64::from((p >> 16) & 0xff);
            let g = f64::from((p >> 8) & 0xff);
            let b = f64::from(p & 0xff);
            sum += (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0;
            count += 1.0;
        }
    }
    (count > 0.0).then(|| sum / count)
}

/// `control`'s client area as `WM_PRINTCLIENT` draws it: the width and the
/// `0x00RRGGBB` pixels, row by row from the top; `None` when the area is
/// under 7 px either way or the bitmap fails. The bitmap starts mid-gray.
pub fn client_pixels(control: Hwnd) -> Option<(usize, Vec<u32>)> {
    let (w, h) = control.client_size();
    let (w, h) = (w.max(0), h.max(0));
    if w <= 6 || h <= 6 {
        return None;
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: u32::try_from(std::mem::size_of::<BITMAPINFOHEADER>()).unwrap_or(0),
            biWidth: w,
            biHeight: h.saturating_neg(),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut c_void = std::ptr::null_mut();
    let width = usize::try_from(w).ok()?;
    let n = width.checked_mul(usize::try_from(h).ok()?)?;
    // SAFETY: the DIB section is w by h 32-bit pixels, written by the
    // control during the send and copied before it is deleted.
    unsafe {
        let dc = CreateCompatibleDC(None);
        let made = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0);
        let bitmap = match made {
            Ok(b) if !bits.is_null() => b,
            other => {
                if let Ok(b) = other {
                    let _ = DeleteObject(b.into());
                }
                let _ = DeleteDC(dc);
                return None;
            }
        };
        let pixels = std::slice::from_raw_parts_mut(bits.cast::<u32>(), n);
        pixels.fill(0x0080_8080);
        let old = SelectObject(dc, bitmap.into());
        control.send(
            WM_PRINTCLIENT,
            dc.0 as usize,
            (PRF_CLIENT | PRF_ERASEBKGND) as isize,
        );
        let out = pixels.iter().map(|p| p & 0x00ff_ffff).collect();
        SelectObject(dc, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        Some((width, out))
    }
}
