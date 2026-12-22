//! A UI Automation client in this process that records the notification
//! events raised in one window, as a screen reader receives them. Test
//! support: the display tests read the announcements through it.

use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, IUIAutomation5, IUIAutomationElement, IUIAutomationNotificationEventHandler,
    IUIAutomationNotificationEventHandler_Impl, NotificationKind, NotificationProcessing,
    TreeScope_Subtree,
};
use windows::core::BSTR;
use windows_core::{Ref, implement};

use super::window::Hwnd;

/// The notification texts heard, in order.
pub type Heard = Arc<Mutex<Vec<String>>>;

/// How long UI Automation waits for the window's thread to answer while the
/// client registers. Past it, registration fails with `ERROR_TIMEOUT`; the
/// 2 s default is short enough for a stall in a coverage-instrumented build.
pub const CONNECTION_TIMEOUT_MS: u32 = 10_000;

#[implement(IUIAutomationNotificationEventHandler)]
struct Handler(Heard);

impl IUIAutomationNotificationEventHandler_Impl for Handler_Impl {
    fn HandleNotificationEvent(
        &self,
        _sender: Ref<IUIAutomationElement>,
        _kind: NotificationKind,
        _processing: NotificationProcessing,
        text: &BSTR,
        _activity: &BSTR,
    ) -> windows::core::Result<()> {
        if let Ok(mut heard) = self.0.lock() {
            heard.push(text.display().to_string());
        }
        Ok(())
    }
}

/// Registers a client for the notifications of `window` and its
/// children, adding each text to `heard`; calls `ready`, then `wait`, then
/// removes the client. Call it on a thread other than the window's, which
/// handles messages meanwhile: UI Automation sends messages to the window
/// while it registers.
pub fn listen(
    window: Hwnd,
    heard: Heard,
    ready: impl FnOnce(),
    wait: impl FnOnce(),
) -> windows::core::Result<()> {
    let raw: HWND = window.raw();
    // SAFETY: COM is initialized for this thread and uninitialized after
    // every interface it created is released.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let run = || -> windows::core::Result<()> {
            let uia: IUIAutomation5 =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            uia.SetConnectionTimeout(CONNECTION_TIMEOUT_MS)?;
            let element = uia.ElementFromHandle(raw)?;
            let handler: IUIAutomationNotificationEventHandler = Handler(heard).into();
            uia.AddNotificationEventHandler(&element, TreeScope_Subtree, None, &handler)?;
            ready();
            wait();
            uia.RemoveAllEventHandlers()
        };
        let result = run();
        CoUninitialize();
        result
    }
}
