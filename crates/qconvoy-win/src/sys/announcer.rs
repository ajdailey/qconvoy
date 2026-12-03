//! Screen reader announcements: a UI Automation provider served for one
//! control, on which notification events carry the text to speak. The
//! event holds the text, so a screen reader speaks the text of the moment
//! it was raised, once. The provider is the control's own: a notification
//! raised on the host provider of `UiaHostProviderFromHwnd` succeeds
//! and reaches no client.

use std::ffi::c_void;
use std::mem::ManuallyDrop;

use log::warn;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    IRawElementProviderSimple, IRawElementProviderSimple_Impl, NotificationKind_Other,
    NotificationProcessing, NotificationProcessing_All, NotificationProcessing_MostRecent,
    ProviderOptions, ProviderOptions_ServerSideProvider, ProviderOptions_UseComThreading,
    UIA_ControlTypePropertyId, UIA_NamePropertyId, UIA_PATTERN_ID, UIA_PROPERTY_ID,
    UIA_TextControlTypeId, UiaDisconnectProvider, UiaHostProviderFromHwnd,
    UiaRaiseNotificationEvent, UiaReturnRawElementProvider, UiaRootObjectId,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{WM_GETOBJECT, WM_NCDESTROY};
use windows::core::{BSTR, IUnknown, Interface};
use windows_core::implement;

use super::window::Hwnd;

const SUBCLASS_ID: usize = 0x5143_414e;

/// How a screen reader treats a notification while earlier ones of the
/// same activity wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speak {
    /// Every notification is spoken, in order.
    Each,
    /// A notification replaces the waiting ones of its activity.
    Latest,
}

/// The element of a text control: its name is the control's text.
#[implement(IRawElementProviderSimple)]
struct Provider {
    hwnd: isize,
}

impl Provider {
    fn hwnd(&self) -> Hwnd {
        Hwnd::from_value(self.hwnd)
    }
}

impl IRawElementProviderSimple_Impl for Provider_Impl {
    fn ProviderOptions(&self) -> windows::core::Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }

    fn GetPatternProvider(&self, _pattern: UIA_PATTERN_ID) -> windows::core::Result<IUnknown> {
        // S_OK with no pattern.
        Err(windows::core::Error::empty())
    }

    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> windows::core::Result<VARIANT> {
        Ok(if property == UIA_NamePropertyId {
            VARIANT::from(self.hwnd().text().as_str())
        } else if property == UIA_ControlTypePropertyId {
            VARIANT::from(UIA_TextControlTypeId.0)
        } else {
            VARIANT::default()
        })
    }

    fn HostRawElementProvider(&self) -> windows::core::Result<IRawElementProviderSimple> {
        // SAFETY: plain handle call.
        unsafe { UiaHostProviderFromHwnd(self.hwnd().raw()) }
    }
}

/// A control whose UI Automation element raises announcements.
pub struct Announcer {
    provider: IRawElementProviderSimple,
}

impl Announcer {
    /// Serves `control`'s element from this provider until the control is
    /// destroyed: a Text element named by the control's text. Call once
    /// per control.
    pub fn attach(control: Hwnd) -> Announcer {
        let provider: IRawElementProviderSimple = Provider {
            hwnd: control.value(),
        }
        .into();
        let held = provider.clone().into_raw();
        // SAFETY: the subclass data is one reference to the provider,
        // released at WM_NCDESTROY, or here when the subclass is not set.
        unsafe {
            if !SetWindowSubclass(
                control.raw(),
                Some(provider_proc),
                SUBCLASS_ID,
                held as usize,
            )
            .as_bool()
            {
                warn!("announcer not attached");
                drop(IRawElementProviderSimple::from_raw(held));
            }
        }
        Announcer { provider }
    }

    /// Raises a notification with `text` under `activity`; a failure is
    /// logged.
    pub fn notify(&self, text: &str, activity: &str, speak: Speak) {
        let processing: NotificationProcessing = match speak {
            Speak::Each => NotificationProcessing_All,
            Speak::Latest => NotificationProcessing_MostRecent,
        };
        // SAFETY: the provider and strings live for the call.
        let raised = unsafe {
            UiaRaiseNotificationEvent(
                &self.provider,
                NotificationKind_Other,
                processing,
                &BSTR::from(text),
                &BSTR::from(activity),
            )
        };
        if let Err(e) = raised {
            warn!("announcement not raised: {e}");
        }
    }
}

/// Raises a notification with `text` on `control`'s host provider
/// (`UiaHostProviderFromHwnd`); the tests compare it with [`Announcer`].
pub fn notify_host(control: Hwnd, text: &str) {
    // SAFETY: the provider and strings live for the call.
    unsafe {
        if let Ok(p) = UiaHostProviderFromHwnd(control.raw()) {
            let _ = UiaRaiseNotificationEvent(
                &p,
                NotificationKind_Other,
                NotificationProcessing_All,
                &BSTR::from(text),
                &BSTR::from("qconvoy-host"),
            );
        }
    }
}

unsafe extern "system" fn provider_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: `data` is the reference `Announcer::attach` stored; it is
    // borrowed for WM_GETOBJECT and released once at WM_NCDESTROY.
    unsafe {
        // The object id is a 32-bit value in a pointer-sized parameter.
        if msg == WM_GETOBJECT && lparam.0 as i32 == UiaRootObjectId {
            let provider =
                ManuallyDrop::new(IRawElementProviderSimple::from_raw(data as *mut c_void));
            return UiaReturnRawElementProvider(hwnd, wparam, lparam, &*provider);
        }
        if msg == WM_NCDESTROY {
            let provider = IRawElementProviderSimple::from_raw(data as *mut c_void);
            let _ = UiaReturnRawElementProvider(
                hwnd,
                WPARAM(0),
                LPARAM(0),
                None::<&IRawElementProviderSimple>,
            );
            let _ = UiaDisconnectProvider(&provider);
            let _ = RemoveWindowSubclass(hwnd, Some(provider_proc), SUBCLASS_ID);
        }
        DefSubclassProc(hwnd, msg, wparam, lparam)
    }
}
