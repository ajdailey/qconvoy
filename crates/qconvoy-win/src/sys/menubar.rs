//! The dark menu bar and the menu theme. UNDOCUMENTED WINDOWS INTERFACES:
//! Windows draws a menu bar through the messages `WM_UAHDRAWMENU` (0x91)
//! and `WM_UAHDRAWMENUITEM` (0x92) and their structs, and uxtheme exports
//! `SetPreferredAppMode` (ordinal 135, Windows 10 1903 and later) and
//! `FlushMenuThemes` (ordinal 136) by ordinal only. None of them is in the
//! SDK; the layouts are the ones Windows 10 and 11 use. Each is optional: a
//! message that never arrives leaves the native light bar, and a missing
//! ordinal leaves the menus on the side they started on.
//!
//! While a window's bar is dark, a subclass fills the bar, draws each item
//! (hot, selected, disabled, the mnemonic underline unless the keyboard
//! cue is off) in the DC Windows hands it, which holds the menu font at the
//! window's DPI, and paints the light line Windows leaves under the bar.
//! The native `HMENU` stays, so keys, mnemonics and screen readers are
//! unchanged.

use windows::Win32::Foundation::{COLORREF, FARPROC, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateSolidBrush, DT_CENTER, DT_HIDEPREFIX,
    DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, FillRect, GetPixel, GetWindowDC,
    HDC, MapWindowPoints, ReleaseDC, SRCCOPY, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::UI::Controls::{
    DRAWITEMSTRUCT, ODS_DISABLED, ODS_GRAYED, ODS_HOTLIGHT, ODS_INACTIVE, ODS_NOACCEL, ODS_SELECTED,
};
use windows::Win32::UI::Shell::{
    DefSubclassProc, GetWindowSubclass, RemoveWindowSubclass, SetWindowSubclass,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCSTR, w};

use super::window::Hwnd;

const WM_UAHDRAWMENU: u32 = 0x0091;
const WM_UAHDRAWMENUITEM: u32 = 0x0092;
const MENU_ID: usize = 0x5146;
/// The first Windows build with `SetPreferredAppMode` at ordinal 135.
const APP_MODE_BUILD: u32 = 18362;

/// `UAHMENU` (undocumented): the menu and DC of `WM_UAHDRAWMENU`.
#[repr(C)]
struct UahMenu {
    hmenu: HMENU,
    hdc: HDC,
    flags: u32,
}

/// The leading fields of `UAHDRAWMENUITEM` (undocumented); the item's
/// position follows `um`.
#[repr(C)]
struct UahDrawMenuItem {
    dis: DRAWITEMSTRUCT,
    um: UahMenu,
    position: i32,
}

/// The colors of a dark menu bar.
#[derive(Debug, PartialEq, Eq)]
pub struct BarColors {
    /// The bar and the line under it.
    pub back: u32,
    /// An item under the pointer.
    pub hot: u32,
    /// An open item.
    pub selected: u32,
    /// Item text.
    pub text: u32,
    /// Disabled item text.
    pub dim: u32,
}

/// Draws `window`'s menu bar in `colors`, or returns it to the native
/// drawing with none, and repaints it.
pub fn set_bar_colors(window: Hwnd, colors: Option<&'static BarColors>) {
    // SAFETY: the subclass data points at a static; plain handle calls.
    unsafe {
        if GetMenu(window.raw()).is_invalid() {
            return;
        }
        match colors {
            Some(c) => {
                let data = std::ptr::from_ref(c) as usize;
                let _ = SetWindowSubclass(window.raw(), Some(bar_proc), MENU_ID, data);
            }
            None => {
                let _ = RemoveWindowSubclass(window.raw(), Some(bar_proc), MENU_ID);
            }
        }
        let _ = DrawMenuBar(window.raw());
    }
}

/// True while `window`'s menu bar is drawn dark.
pub fn bar_colors_set(window: Hwnd) -> bool {
    let mut data = 0usize;
    // SAFETY: data is a valid out pointer.
    unsafe { GetWindowSubclass(window.raw(), Some(bar_proc), MENU_ID, Some(&mut data)) }.as_bool()
}

fn fill(dc: HDC, r: &RECT, rgb: u32) {
    // SAFETY: the brush is deleted after the fill; the DC is the caller's.
    unsafe {
        let brush = CreateSolidBrush(COLORREF(rgb));
        FillRect(dc, r, brush);
        let _ = DeleteObject(brush.into());
    }
}

/// The menu bar's rectangle in window coordinates.
fn bar_rect(hwnd: HWND) -> Option<RECT> {
    let mut info = MENUBARINFO {
        cbSize: u32::try_from(std::mem::size_of::<MENUBARINFO>()).unwrap_or(0),
        ..Default::default()
    };
    let mut win = RECT::default();
    // SAFETY: out structs with their sizes set.
    unsafe {
        GetMenuBarInfo(hwnd, OBJID_MENU, 0, &mut info).ok()?;
        GetWindowRect(hwnd, &mut win).ok()?;
    }
    let mut r = info.rcBar;
    r.left = r.left.saturating_sub(win.left);
    r.right = r.right.saturating_sub(win.left);
    r.top = r.top.saturating_sub(win.top);
    r.bottom = r.bottom.saturating_sub(win.top);
    Some(r)
}

/// The row under the menu bar, in window coordinates: the client area's
/// top edge less one pixel.
fn line_rect(hwnd: HWND) -> Option<RECT> {
    let mut client = RECT::default();
    let mut win = RECT::default();
    // SAFETY: out structs; MapWindowPoints converts two points in place.
    unsafe {
        GetClientRect(hwnd, &mut client).ok()?;
        let mut pts = [
            POINT {
                x: client.left,
                y: client.top,
            },
            POINT {
                x: client.right,
                y: client.bottom,
            },
        ];
        MapWindowPoints(Some(hwnd), None, &mut pts);
        GetWindowRect(hwnd, &mut win).ok()?;
        let top = pts[0].y.saturating_sub(win.top);
        Some(RECT {
            left: pts[0].x.saturating_sub(win.left),
            right: pts[1].x.saturating_sub(win.left),
            top: top.saturating_sub(1),
            bottom: top,
        })
    }
}

fn paint_line(hwnd: HWND, rgb: u32) {
    let Some(r) = line_rect(hwnd) else { return };
    // SAFETY: the window DC is released after the fill.
    unsafe {
        let dc = GetWindowDC(Some(hwnd));
        if !dc.is_invalid() {
            fill(dc, &r, rgb);
            ReleaseDC(Some(hwnd), dc);
        }
    }
}

fn draw_item(item: &UahDrawMenuItem, c: &BarColors) {
    let dis = &item.dis;
    let state = dis.itemState;
    let back = if state.0 & ODS_SELECTED.0 != 0 {
        c.selected
    } else if state.0 & ODS_HOTLIGHT.0 != 0 {
        c.hot
    } else {
        c.back
    };
    let dimmed = (state.0 & ODS_GRAYED.0 != 0)
        || (state.0 & ODS_DISABLED.0 != 0)
        || (state.0 & ODS_INACTIVE.0 != 0);
    fill(dis.hDC, &dis.rcItem, back);
    let mut text = [0u16; 256];
    let mut info = MENUITEMINFOW {
        cbSize: u32::try_from(std::mem::size_of::<MENUITEMINFOW>()).unwrap_or(0),
        fMask: MIIM_STRING,
        dwTypeData: windows::core::PWSTR(text.as_mut_ptr()),
        cch: 255,
        ..Default::default()
    };
    let position = u32::try_from(item.position).unwrap_or(u32::MAX);
    // SAFETY: the buffer and its length bound the write.
    let read = unsafe { GetMenuItemInfoW(item.um.hmenu, position, true, &mut info) }.is_ok();
    if !read {
        return;
    }
    let len = text.iter().position(|u| *u == 0).unwrap_or(0);
    let mut format = DT_CENTER | DT_SINGLELINE | DT_VCENTER;
    if state.0 & ODS_NOACCEL.0 != 0 {
        format |= DT_HIDEPREFIX;
    }
    let mut r = dis.rcItem;
    if let Some(t) = text.get_mut(..len) {
        // SAFETY: the DC is the message's; the text and rectangle live for
        // the call.
        unsafe {
            SetBkMode(dis.hDC, TRANSPARENT);
            SetTextColor(dis.hDC, COLORREF(if dimmed { c.dim } else { c.text }));
            DrawTextW(dis.hDC, t, &mut r, format);
        }
    }
}

unsafe extern "system" fn bar_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: set_bar_colors stored a pointer to a static BarColors.
    let c = unsafe { &*(data as *const BarColors) };
    match msg {
        WM_UAHDRAWMENU if lparam.0 != 0 => {
            // SAFETY: the message's lparam is a UAHMENU for the call.
            let menu = unsafe { &*(lparam.0 as *const UahMenu) };
            if let Some(r) = bar_rect(hwnd) {
                fill(menu.hdc, &r, c.back);
            }
            LRESULT(0)
        }
        WM_UAHDRAWMENUITEM if lparam.0 != 0 => {
            // SAFETY: the message's lparam is a UAHDRAWMENUITEM for the call.
            draw_item(unsafe { &*(lparam.0 as *const UahDrawMenuItem) }, c);
            LRESULT(0)
        }
        WM_NCPAINT | WM_NCACTIVATE => {
            // SAFETY: the subclass contract.
            let reply = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            paint_line(hwnd, c.back);
            reply
        }
        WM_PRINT if lparam.0 & PRF_NONCLIENT as isize != 0 => {
            // SAFETY: the subclass contract; the DC is the message's.
            let reply = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            if let Some(r) = line_rect(hwnd) {
                fill(HDC(wparam.0 as *mut std::ffi::c_void), &r, c.back);
            }
            reply
        }
        // SAFETY: the subclass contract.
        _ => unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) },
    }
}

pub(super) fn uxtheme(ordinal: usize) -> FARPROC {
    // SAFETY: a system DLL from System32 only; an ordinal is passed as the
    // name pointer's low word, as GetProcAddress takes it.
    unsafe {
        let module = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        GetProcAddress(module, PCSTR(ordinal as *const u8))
    }
}

/// Sets the side pop-up menus and the menu theme draw from now on
/// (`SetPreferredAppMode` force dark or force light, then
/// `FlushMenuThemes`); false where Windows lacks them.
pub fn set_menu_side(dark: bool, build: u32) -> bool {
    if build < APP_MODE_BUILD {
        return false;
    }
    let (Some(mode), Some(flush)) = (uxtheme(135), uxtheme(136)) else {
        return false;
    };
    // SAFETY: the ordinals' signatures on Windows 10 1903 and later:
    // `int SetPreferredAppMode(int)` and `void FlushMenuThemes(void)`.
    unsafe {
        let mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(mode);
        let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
        mode(if dark { 2 } else { 3 });
        flush();
    }
    true
}

/// How [`bar_luminance`] reads the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Read {
    /// The screen's pixels through the window's DC, where the window shows.
    Screen,
    /// The window painted into a memory DC by `WM_PRINT`, shown or not.
    Printed,
}

/// The mean luminance, 0 to 1, of `window`'s menu bar and of the row under
/// it; `None` without a bar.
pub fn bar_luminance(window: Hwnd, how: Read) -> Option<(f64, f64)> {
    let hwnd = window.raw();
    let bar = bar_rect(hwnd)?;
    let line = line_rect(hwnd)?;
    let mut win = RECT::default();
    // SAFETY: out struct.
    unsafe { GetWindowRect(hwnd, &mut win).ok()? };
    let (w, h) = (
        win.right.saturating_sub(win.left),
        win.bottom.saturating_sub(win.top),
    );
    if bar.right.saturating_sub(bar.left) <= 8 || w <= 0 || h <= 0 {
        return None;
    }
    // SAFETY: the DCs and bitmap are released before return; GetPixel
    // reads inside the bitmap.
    unsafe {
        let src = GetWindowDC(Some(hwnd));
        let mem = CreateCompatibleDC(Some(src));
        let bitmap = CreateCompatibleBitmap(src, w, h);
        let old = SelectObject(mem, bitmap.into());
        match how {
            Read::Screen => {
                let _ = BitBlt(mem, 0, 0, w, h, Some(src), 0, 0, SRCCOPY);
            }
            Read::Printed => {
                window.send(
                    WM_PRINT,
                    mem.0 as usize,
                    (PRF_NONCLIENT | PRF_CLIENT | PRF_ERASEBKGND) as isize,
                );
            }
        }
        let mean = |r: &RECT| {
            let (mut sum, mut n) = (0f64, 0f64);
            for y in r.top.max(0)..r.bottom.min(h) {
                for x in r.left.saturating_add(2).max(0)..r.right.saturating_sub(2).min(w) {
                    let p = GetPixel(mem, x, y).0;
                    let (rr, g, b) = (p & 0xff, (p >> 8) & 0xff, (p >> 16) & 0xff);
                    sum += (0.2126 * f64::from(rr) + 0.7152 * f64::from(g) + 0.0722 * f64::from(b))
                        / 255.0;
                    n += 1.0;
                }
            }
            if n > 0.0 { sum / n } else { 0.5 }
        };
        let inner = RECT {
            top: bar.top.saturating_add(2),
            bottom: bar.bottom.saturating_sub(2),
            ..bar
        };
        let out = (mean(&inner), mean(&line));
        SelectObject(mem, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(mem);
        ReleaseDC(Some(hwnd), src);
        Some(out)
    }
}

/// True when the screen point at the middle of `window`'s menu bar shows
/// that window, so a read of its pixels reads it.
pub fn bar_on_screen(window: Hwnd) -> bool {
    let mut info = MENUBARINFO {
        cbSize: u32::try_from(std::mem::size_of::<MENUBARINFO>()).unwrap_or(0),
        ..Default::default()
    };
    // SAFETY: out struct with its size set; plain calls.
    unsafe {
        if GetMenuBarInfo(window.raw(), OBJID_MENU, 0, &mut info).is_err() {
            return false;
        }
        let p = POINT {
            x: info.rcBar.left.saturating_add(info.rcBar.right) / 2,
            y: info.rcBar.top.saturating_add(info.rcBar.bottom) / 2,
        };
        let at = WindowFromPoint(p);
        Hwnd::of(GetAncestor(at, GA_ROOT)) == window
    }
}

/// Shows `window` above other windows without activating it, so its
/// pixels can be read from the screen; tests call it.
pub fn show_on_top(window: Hwnd) {
    // SAFETY: plain handle call.
    let _ = unsafe {
        SetWindowPos(
            window.raw(),
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        )
    };
}
