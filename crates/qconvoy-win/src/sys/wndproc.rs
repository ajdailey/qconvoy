//! The window class, window creation, the window procedure and the control
//! subclass procedure.

use std::cell::Cell;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{HBRUSH, HDC};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::NMHDR;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_RETURN;
use windows::Win32::UI::Shell::DefSubclassProc;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::HSTRING;

use super::window::{CLASS, ColorKind, Dc, Event, Handler, Hwnd, Rect, mods};

fn register_class() {
    thread_local!(static DONE: Cell<bool> = const { Cell::new(false) });
    if DONE.with(|d| d.replace(true)) {
        return;
    }
    // SAFETY: the class struct is fully initialized and the strings static.
    unsafe {
        let instance = GetModuleHandleW(None).unwrap_or_default();
        let class = WNDCLASSEXW {
            cbSize: u32::try_from(std::mem::size_of::<WNDCLASSEXW>()).unwrap_or(0),
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: HBRUSH::default(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassExW(&class);
    }
}

/// How a top-level window is created.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The main window: resizable, minimize and maximize boxes.
    Main,
    /// A dialog owned by another window, resizable or not.
    Dialog {
        /// Resizable.
        resizable: bool,
    },
}

/// Creates a hidden top-level window of the crate's class, `w` by `h`
/// pixels, whose messages go to `handler`.
pub fn create(
    kind: Kind,
    owner: Hwnd,
    title: &str,
    w: i32,
    h: i32,
    handler: Rc<dyn Handler>,
) -> Hwnd {
    register_class();
    let (style, ex) = match kind {
        Kind::Main => (WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, WS_EX_CONTROLPARENT),
        Kind::Dialog { resizable } => {
            let base = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
            let style = if resizable {
                base | WS_THICKFRAME
            } else {
                base
            };
            (style, WS_EX_CONTROLPARENT | WS_EX_DLGMODALFRAME)
        }
    };
    let boxed: *mut Rc<dyn Handler> = Box::into_raw(Box::new(handler));
    // SAFETY: the class exists; the boxed handler pointer is taken over by
    // the window at WM_NCCREATE and freed at WM_NCDESTROY.
    let hwnd = unsafe {
        let instance = GetModuleHandleW(None).unwrap_or_default();
        CreateWindowExW(
            ex,
            CLASS,
            &HSTRING::from(title),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            w,
            h,
            (!owner.is_none()).then(|| owner.raw()),
            None,
            Some(instance.into()),
            Some(boxed as *const c_void),
        )
    };
    match hwnd {
        Ok(h) => Hwnd::of(h),
        Err(e) => {
            log::error!("window not created: {e}");
            // SAFETY: the window never took the box.
            drop(unsafe { Box::from_raw(boxed) });
            Hwnd::NONE
        }
    }
}

fn loword(v: usize) -> u16 {
    u16::try_from(v & 0xffff).unwrap_or(0)
}

fn hiword(v: usize) -> u16 {
    u16::try_from((v >> 16) & 0xffff).unwrap_or(0)
}

fn point(lparam: isize) -> (i32, i32) {
    let v = lparam as usize;
    (i32::from(loword(v) as i16), i32::from(hiword(v) as i16))
}

/// Decodes `msg`, or none for a message the frontend leaves to the default.
///
/// # Safety
/// `lparam` must be the message's own parameter.
unsafe fn decode<'a>(msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<Event<'a>> {
    let w = wparam.0;
    Some(match msg {
        WM_COMMAND => Event::Command {
            id: loword(w),
            code: hiword(w),
            control: Hwnd::from_value(lparam.0),
        },
        WM_NOTIFY => {
            // SAFETY: WM_NOTIFY's lparam points at an NMHDR for the call.
            let hdr = unsafe { &*(lparam.0 as *const NMHDR) };
            // SAFETY: `lparam` is this WM_NOTIFY's own pointer and `hdr` was
            // read from it, as `decode_notify` requires.
            let what = unsafe { super::controls::decode_notify(hdr, lparam.0) };
            Event::Notify {
                from: Hwnd::of(hdr.hwndFrom),
                what,
            }
        }
        WM_SIZE => Event::Size,
        WM_GETMINMAXINFO => Event::MinSize,
        WM_CLOSE => Event::Close,
        WM_DESTROY => Event::Destroy,
        WM_SETCURSOR => Event::SetCursor,
        WM_CONTEXTMENU => Event::ContextMenu {
            from: Hwnd::from_value(w as isize),
            at: (lparam.0 != -1).then(|| point(lparam.0)),
        },
        WM_MOUSEMOVE | WM_LBUTTONUP => {
            let (x, y) = point(lparam.0);
            Event::Mouse {
                x,
                y,
                up: msg == WM_LBUTTONUP,
            }
        }
        WM_CAPTURECHANGED => Event::CaptureLost,
        WM_TIMER => Event::Timer(w),
        WM_DPICHANGED => {
            // SAFETY: WM_DPICHANGED's lparam points at the suggested RECT.
            Event::DpiChanged(Rect::from_raw(unsafe { *(lparam.0 as *const RECT) }))
        }
        WM_SETTINGCHANGE => Event::SettingChange,
        WM_QUERYENDSESSION => Event::QueryEndSession,
        WM_ENDSESSION => Event::EndSession(w != 0),
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN => Event::Color {
            dc: Dc(HDC(w as *mut c_void)),
            control: Hwnd::from_value(lparam.0),
            kind: match msg {
                WM_CTLCOLORSTATIC => ColorKind::Static,
                WM_CTLCOLOREDIT => ColorKind::Edit,
                WM_CTLCOLORLISTBOX => ColorKind::List,
                _ => ColorKind::Button,
            },
        },
        WM_ERASEBKGND => Event::Erase(Dc(HDC(w as *mut c_void))),
        WM_ACTIVATE => Event::Activate(loword(w) != 0),
        m if (WM_APP..0xC000).contains(&m) => Event::App(m.saturating_sub(WM_APP)),
        _ => return None,
    })
}

/// Writes the minimum tracking size into `WM_GETMINMAXINFO`'s struct:
/// the packed minimum client size plus `frame`, the window's frame, title
/// and menu bar.
///
/// # Safety
/// `lparam` must be the message's MINMAXINFO pointer.
unsafe fn set_min_size(lparam: LPARAM, packed: isize, frame: (i32, i32), work: Rect) {
    // SAFETY: per the contract.
    let info = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
    let v = packed as usize;
    // Never wider or taller than the work area: the window fits the screen
    // and its layout fits the window.
    info.ptMinTrackSize.x = i32::from(hiword(v)).saturating_add(frame.0).min(work.w);
    info.ptMinTrackSize.y = i32::from(loword(v)).saturating_add(frame.1).min(work.h);
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: the window procedure contract: hwnd is this window, lparam the
    // message's parameter; GWLP_USERDATA holds the boxed handler or 0.
    unsafe {
        if msg == WM_NCCREATE {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Rc<dyn Handler>;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let handler = Rc::clone(&*ptr);
        if msg == WM_NCDESTROY {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
        }
        let reply = catch_unwind(AssertUnwindSafe(|| {
            decode(msg, wparam, lparam).and_then(|e| handler.event(Hwnd::of(hwnd), e))
        }))
        .unwrap_or_else(|_| {
            log::error!("window message {msg:#x} panicked");
            None
        });
        match reply {
            Some(v) if msg == WM_GETMINMAXINFO => {
                let w = Hwnd::of(hwnd);
                let (outer, (cw, ch)) = (w.window_rect(), w.client_size());
                // A minimized window has no client area to measure.
                let frame = if cw > 0 && ch > 0 {
                    (outer.w.saturating_sub(cw), outer.h.saturating_sub(ch))
                } else {
                    (0, 0)
                };
                set_min_size(lparam, v, frame, w.work_area());
                LRESULT(0)
            }
            Some(v) => LRESULT(v),
            None => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

fn root_handler(hwnd: HWND) -> Option<Rc<dyn Handler>> {
    // SAFETY: the root's GWLP_USERDATA holds a boxed handler only when it is
    // of the crate's class; others are checked by class name first.
    unsafe {
        let root = GetAncestor(hwnd, GA_ROOT);
        if Hwnd::of(root).class() != "QConvoyWindow" {
            return None;
        }
        let ptr = GetWindowLongPtrW(root, GWLP_USERDATA) as *const Rc<dyn Handler>;
        (!ptr.is_null()).then(|| Rc::clone(&*ptr))
    }
}

/// A subclassed control's `WM_GETDLGCODE`. A multi-line edit asks for every
/// key, so Tab and Escape would reach it; in a window that is not a dialog
/// it then sends Tab's focus move to a parent that ignores it and posts
/// `WM_CLOSE` to the parent on Escape, which quits a main window. Its code
/// leaves Tab and Escape to the dialog keys, and keeps Enter for an editable
/// one.
///
/// # Safety
/// The subclass procedure's parameters.
unsafe fn dialog_code(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) -> isize {
    // SAFETY: the subclass contract.
    let code = unsafe { DefSubclassProc(hwnd, WM_GETDLGCODE, wparam, lparam) }.0;
    let style = Hwnd::of(hwnd).style();
    if style & (ES_MULTILINE as u32) == 0 {
        return code;
    }
    let mut code = code & !((DLGC_WANTALLKEYS | DLGC_WANTTAB) as isize);
    let msg = lparam.0 as *const MSG;
    // SAFETY: a non-null lparam is the message IsDialogMessageW is handling.
    let enter = !msg.is_null()
        && unsafe { (*msg).message == WM_KEYDOWN && (*msg).wParam.0 == usize::from(VK_RETURN.0) };
    if enter && style & (ES_READONLY as u32) == 0 {
        code |= DLGC_WANTMESSAGE as isize;
    }
    code
}

pub(super) unsafe extern "system" fn subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if msg == WM_GETDLGCODE {
        // SAFETY: the subclass contract.
        return LRESULT(unsafe { dialog_code(hwnd, wparam, lparam) });
    }
    let event = match msg {
        WM_KEYDOWN | WM_SYSKEYDOWN => Some(Event::Key {
            from: Hwnd::of(hwnd),
            vk: loword(wparam.0),
            mods: mods(),
        }),
        WM_CONTEXTMENU => Some(Event::ContextMenu {
            from: Hwnd::of(hwnd),
            at: (lparam.0 != -1).then(|| point(lparam.0)),
        }),
        _ => None,
    };
    if let Some(event) = event
        && let Some(handler) = root_handler(hwnd)
    {
        let reply = catch_unwind(AssertUnwindSafe(|| {
            handler.event(Hwnd::of(hwnd).root(), event)
        }))
        .unwrap_or(None);
        if let Some(v) = reply {
            return LRESULT(v);
        }
    }
    // SAFETY: the subclass contract.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}
