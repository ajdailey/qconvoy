//! The dark title bar, the system's dark control themes, the app-mode
//! setting and accessible names.

use std::cell::Cell;

use windows::Win32::Foundation::{ERROR_SUCCESS, HWND, POINT};
use windows::Win32::Graphics::Dwm::{
    DWMWA_USE_IMMERSIVE_DARK_MODE, DwmGetWindowAttribute, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetPixel,
    ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
};
use windows::Win32::UI::Accessibility::{
    CLSID_AccPropServices, CUIAutomation, IAccPropServices, IUIAutomation, PROPID_ACC_NAME,
};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::Controls::SetWindowTheme;
use windows::Win32::UI::WindowsAndMessaging::{
    CHILDID_SELF, GA_ROOT, GetAncestor, OBJID_CLIENT, SPI_GETHIGHCONTRAST, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    SetWindowPos, SystemParametersInfoW, WS_HSCROLL, WS_VSCROLL, WindowFromPoint,
};
use windows::core::{HSTRING, PCWSTR, w};

use super::window::Hwnd;

/// Sets or clears the dark title bar of a top-level window and redraws
/// its frame without activating it: activating a main window that a modal
/// dialog has disabled moves the activation off the dialog, which then
/// repaints its title bar before its own attribute changes.
pub fn set_dark_title(hwnd: Hwnd, dark: bool) {
    let value = i32::from(dark);
    // SAFETY: the attribute is a 4-byte BOOL read during the call.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd.raw(),
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            std::ptr::from_ref(&value).cast(),
            4,
        );
        let _ = SetWindowPos(
            hwnd.raw(),
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

thread_local!(static CONTRAST: Cell<Option<bool>> = const { Cell::new(None) });

/// Sets whether [`contrast_theme`] reports one on this thread in place of
/// Windows' answer; `None` reads Windows' again.
pub fn simulate_contrast(on: Option<bool>) {
    CONTRAST.with(|c| c.set(on));
}

/// True while a Windows contrast theme is on; the simulated answer while one
/// is set on this thread.
pub fn contrast_theme() -> bool {
    CONTRAST.with(Cell::get).unwrap_or_else(read_contrast)
}

fn read_contrast() -> bool {
    let size = u32::try_from(size_of::<HIGHCONTRASTW>()).unwrap_or(0);
    let mut state = HIGHCONTRASTW {
        cbSize: size,
        ..Default::default()
    };
    // SAFETY: Windows writes at most `cbSize` bytes to `state` during the
    // call; the scheme name it points to is Windows' own and is not read.
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            size,
            Some(std::ptr::from_mut(&mut state).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    read.is_ok() && state.dwFlags.contains(HCF_HIGHCONTRASTON)
}

/// True when the window's title bar is dark.
pub fn dark_title(hwnd: Hwnd) -> bool {
    let mut value = 0i32;
    // SAFETY: the attribute is a 4-byte BOOL written during the call.
    let read = unsafe {
        DwmGetWindowAttribute(
            hwnd.raw(),
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            std::ptr::from_mut(&mut value).cast(),
            4,
        )
    };
    read.is_ok() && value != 0
}

/// The mean luminance, 0 to 1, of the middle of `window`'s title bar as the
/// screen shows it; `None` where another window covers it. Tests call it:
/// Windows composes the title bar, so neither `WM_PRINT` nor the window's
/// DC holds it.
pub fn title_luminance(window: Hwnd) -> Option<f64> {
    let win = window.window_rect();
    let (cx, cy) = window.to_screen(0, 0);
    let (cw, _) = window.client_size();
    let (left, right) = (
        cx.saturating_add(cw.saturating_mul(2) / 5),
        cx.saturating_add(cw.saturating_mul(3) / 5),
    );
    let (top, bottom) = (win.y.saturating_add(4), cy.saturating_sub(4));
    let (w, h) = (right.saturating_sub(left), bottom.saturating_sub(top));
    if w <= 4 || h <= 4 {
        return None;
    }
    let middle = POINT {
        x: left.saturating_add(w / 2),
        y: top.saturating_add(h / 2),
    };
    // SAFETY: the screen DC, memory DC and bitmap are released before
    // return; GetPixel reads inside the bitmap.
    unsafe {
        if Hwnd::of(GetAncestor(WindowFromPoint(middle), GA_ROOT)) != window {
            return None;
        }
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bitmap.into());
        let _ = BitBlt(mem, 0, 0, w, h, Some(screen), left, top, SRCCOPY);
        let (mut sum, mut n) = (0f64, 0f64);
        for y in 0..h {
            for x in 0..w {
                let p = GetPixel(mem, x, y).0;
                let (r, g, b) = (p & 0xff, (p >> 8) & 0xff, (p >> 16) & 0xff);
                sum +=
                    (0.2126 * f64::from(r) + 0.7152 * f64::from(g) + 0.0722 * f64::from(b)) / 255.0;
                n += 1.0;
            }
        }
        SelectObject(mem, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        (n > 0.0).then(|| sum / n)
    }
}

/// The visual theme class a control draws with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlTheme {
    /// The default light theme.
    Light,
    /// `DarkMode_Explorer`: buttons, list views, scroll bars.
    DarkExplorer,
    /// `DarkMode_CFD`: edits and combo boxes.
    DarkFields,
    /// `DarkMode_ItemsView`: list view headers.
    DarkItems,
}

/// Sets the visual theme of `control` and its dark-mode allowance, which
/// turns its scroll bars; one showing a scroll bar also redraws its frame,
/// where the scroll bars draw.
pub fn set_control_theme(control: Hwnd, theme: ControlTheme) {
    let name: PCWSTR = match theme {
        ControlTheme::Light => PCWSTR::null(),
        ControlTheme::DarkExplorer => w!("DarkMode_Explorer"),
        ControlTheme::DarkFields => w!("DarkMode_CFD"),
        ControlTheme::DarkItems => w!("DarkMode_ItemsView"),
    };
    let raw: HWND = control.raw();
    allow_dark(control, theme != ControlTheme::Light);
    let scrolls = control.style() & (WS_VSCROLL.0 | WS_HSCROLL.0) != 0;
    // SAFETY: static strings; a null name restores the default theme.
    let _ = unsafe { SetWindowTheme(raw, name, PCWSTR::null()) };
    if scrolls {
        // SAFETY: plain handle call; the window keeps its place and size.
        let _ = unsafe {
            SetWindowPos(
                raw,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            )
        };
    }
}

/// The first Windows build with `AllowDarkModeForWindow` at uxtheme
/// ordinal 133.
const ALLOW_DARK_BUILD: u32 = 17763;

/// Undocumented: uxtheme's `AllowDarkModeForWindow` (ordinal 133, Windows
/// 10 1809 and later), loaded from System32 by ordinal. With it, a dark
/// control theme also turns the window's scroll bars dark; without it
/// (an older build or a missing ordinal) they stay light and nothing else
/// changes.
fn allow_dark(control: Hwnd, dark: bool) {
    thread_local!(static ALLOW: Option<unsafe extern "system" fn(HWND, i32) -> i32> = {
        let build = os_version()
            .rsplit('.')
            .next()
            .and_then(|b| b.parse::<u32>().ok())
            .unwrap_or(0);
        (build >= ALLOW_DARK_BUILD)
            .then(|| super::menubar::uxtheme(133))
            .flatten()
            // SAFETY: ordinal 133's signature on Windows 10 1809 and later:
            // `BOOL AllowDarkModeForWindow(HWND, BOOL)`.
            .map(|f| unsafe {
                std::mem::transmute::<
                    unsafe extern "system" fn() -> isize,
                    unsafe extern "system" fn(HWND, i32) -> i32,
                >(f)
            })
    });
    if let Some(allow) = ALLOW.with(|a| *a) {
        // SAFETY: a live window handle of this thread; the call only sets
        // a window property.
        unsafe { allow(control.raw(), i32::from(dark)) };
    }
}

fn read_dword(
    root: windows::Win32::System::Registry::HKEY,
    key: PCWSTR,
    value: PCWSTR,
) -> Option<u32> {
    let mut data = 0u32;
    let mut size = 4u32;
    // SAFETY: data and size are valid out pointers for a DWORD.
    let status = unsafe {
        RegGetValueW(
            root,
            key,
            value,
            RRF_RT_REG_DWORD,
            None,
            Some(std::ptr::from_mut(&mut data).cast()),
            Some(&mut size),
        )
    };
    (status == ERROR_SUCCESS).then_some(data)
}

/// True when Windows' app mode is dark (`AppsUseLightTheme` 0); light
/// when the value is missing.
pub fn apps_dark() -> bool {
    read_dword(
        HKEY_CURRENT_USER,
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
        w!("AppsUseLightTheme"),
    ) == Some(0)
}

/// Windows' version as `10.0.<build>`, from the registry, which reports it
/// to every program (version calls report a program's manifest's).
pub fn os_version() -> String {
    let key = w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
    let major = read_dword(HKEY_LOCAL_MACHINE, key, w!("CurrentMajorVersionNumber"));
    let minor = read_dword(HKEY_LOCAL_MACHINE, key, w!("CurrentMinorVersionNumber"));
    let mut buf = [0u16; 32];
    let mut size = u32::try_from(std::mem::size_of_val(&buf)).unwrap_or(0);
    // SAFETY: the buffer and its byte size bound the write.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key,
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    let n = buf.iter().position(|u| *u == 0).unwrap_or(0);
    let build = if status == ERROR_SUCCESS {
        String::from_utf16_lossy(buf.get(..n).unwrap_or_default())
    } else {
        String::new()
    };
    match (major, minor) {
        (Some(a), Some(b)) if !build.is_empty() => format!("{a}.{b}.{build}"),
        _ => build,
    }
}

/// Sets the accessible name a screen reader reads for `control`, in place
/// of its window text, through the system's dynamic annotation
/// (`IAccPropServices`).
pub fn set_accessible_name(control: Hwnd, name: &str) {
    // SAFETY: COM is initialized on this thread (process::init); the
    // string lives for the call.
    unsafe {
        let Ok(props) = CoCreateInstance::<_, IAccPropServices>(
            &CLSID_AccPropServices,
            None,
            CLSCTX_INPROC_SERVER,
        ) else {
            return;
        };
        let _ = props.SetHwndPropStr(
            control.raw(),
            OBJID_CLIENT.0 as u32,
            CHILDID_SELF,
            PROPID_ACC_NAME,
            &HSTRING::from(name),
        );
    }
}

/// The name UI Automation reports for `control`, as Narrator reads it.
pub fn accessible_name(control: Hwnd) -> Option<String> {
    // SAFETY: COM is initialized on this thread (process::init); the
    // element and the string are used within the call.
    unsafe {
        let uia: IUIAutomation =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let element = uia.ElementFromHandle(control.raw()).ok()?;
        element.CurrentName().ok().map(|b| b.display().to_string())
    }
}
