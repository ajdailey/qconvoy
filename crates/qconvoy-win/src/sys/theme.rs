//! The dark title bar, the system's dark control themes, the app-mode
//! setting, screen reader announcements and accessible names.

use windows::Win32::Foundation::{ERROR_SUCCESS, HWND};
use windows::Win32::Graphics::Dwm::{
    DWMWA_USE_IMMERSIVE_DARK_MODE, DwmGetWindowAttribute, DwmSetWindowAttribute,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
};
use windows::Win32::UI::Accessibility::{
    CLSID_AccPropServices, CUIAutomation, IAccPropServices, IUIAutomation, NotificationKind_Other,
    NotificationProcessing_MostRecent, PROPID_ACC_NAME, UiaHostProviderFromHwnd,
    UiaRaiseNotificationEvent,
};
use windows::Win32::UI::Controls::SetWindowTheme;
use windows::Win32::UI::WindowsAndMessaging::{
    CHILDID_SELF, OBJID_CLIENT, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SetWindowPos, WS_HSCROLL, WS_VSCROLL,
};
use windows::core::{BSTR, HSTRING, PCWSTR, w};

use super::window::Hwnd;

/// Sets or clears the dark title bar of a top-level window and redraws
/// its frame.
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
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
        );
    }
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

/// Raises a UI Automation notification with `text` on `control`, which a
/// screen reader speaks politely.
pub fn announce(control: Hwnd, text: &str) {
    // SAFETY: the provider and strings live for the call.
    unsafe {
        if let Ok(provider) = UiaHostProviderFromHwnd(control.raw()) {
            let _ = UiaRaiseNotificationEvent(
                &provider,
                NotificationKind_Other,
                NotificationProcessing_MostRecent,
                &BSTR::from(text),
                &BSTR::from("qconvoy-status"),
            );
        }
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
        element.CurrentName().ok().map(|b| b.to_string())
    }
}
