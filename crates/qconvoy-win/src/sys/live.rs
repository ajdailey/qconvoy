//! Screen reader announcements: a polite live region that speaks a
//! control's accessible name, and a UI Automation notification that
//! speaks a given text.

use std::mem::ManuallyDrop;

use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Variant::{VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_I4};
use windows::Win32::UI::Accessibility::{
    CLSID_AccPropServices, CUIAutomation, IAccPropServices, IUIAutomation, IUIAutomationElement2,
    LiveSetting, LiveSetting_Property_GUID, NotificationKind_Other,
    NotificationProcessing_MostRecent, NotifyWinEvent, Polite, UiaHostProviderFromHwnd,
    UiaRaiseNotificationEvent,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CHILDID_SELF, EVENT_OBJECT_LIVEREGIONCHANGED, OBJID_CLIENT,
};
use windows::core::{BSTR, Interface};

use super::window::Hwnd;

/// Makes `control` a polite live region through the system's dynamic
/// annotation (`IAccPropServices`); a failure is logged.
pub fn set_live(control: Hwnd) {
    let var = VARIANT {
        Anonymous: VARIANT_0 {
            Anonymous: ManuallyDrop::new(VARIANT_0_0 {
                vt: VT_I4,
                Anonymous: VARIANT_0_0_0 { lVal: Polite.0 },
                ..Default::default()
            }),
        },
    };
    // SAFETY: COM is initialized on this thread (process::init); the
    // variant holds an integer and is read during the call.
    let set = unsafe {
        CoCreateInstance::<_, IAccPropServices>(&CLSID_AccPropServices, None, CLSCTX_INPROC_SERVER)
            .and_then(|props| {
                props.SetHwndProp(
                    control.raw(),
                    OBJID_CLIENT.0 as u32,
                    CHILDID_SELF,
                    LiveSetting_Property_GUID,
                    &var,
                )
            })
    };
    if let Err(e) = set {
        log::warn!("live region not set: {e}");
    }
}

/// Raises the live-region change of `control`: a screen reader speaks its
/// accessible name after the speech already under way.
pub fn announce(control: Hwnd) {
    // SAFETY: the call takes the window handle and ids by value.
    unsafe {
        NotifyWinEvent(
            EVENT_OBJECT_LIVEREGIONCHANGED,
            control.raw(),
            OBJID_CLIENT.0,
            CHILDID_SELF as i32,
        );
    }
}

/// Raises a UI Automation notification with `text` on `control`, which a
/// screen reader speaks politely, the most recent one replacing any still
/// waiting; a failure is logged.
pub fn notify(control: Hwnd, text: &str) {
    // SAFETY: the provider and strings live for the call.
    let raised = unsafe {
        UiaHostProviderFromHwnd(control.raw()).and_then(|provider| {
            UiaRaiseNotificationEvent(
                &provider,
                NotificationKind_Other,
                NotificationProcessing_MostRecent,
                &BSTR::from(text),
                &BSTR::from("qconvoy-status"),
            )
        })
    };
    if let Err(e) = raised {
        log::warn!("announcement not raised: {e}");
    }
}

/// The live setting UI Automation reports for `control`.
pub fn live_setting(control: Hwnd) -> Option<LiveSetting> {
    // SAFETY: COM is initialized on this thread (process::init); the
    // element is used within the call.
    unsafe {
        let uia: IUIAutomation =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let element = uia.ElementFromHandle(control.raw()).ok()?;
        element
            .cast::<IUIAutomationElement2>()
            .ok()?
            .CurrentLiveSetting()
            .ok()
    }
}
