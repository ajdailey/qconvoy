//! Menus, menu item bitmaps, popup tracking and accelerator tables.

use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PWSTR};

use super::gdi::Bitmap;
use super::window::{Accel, Hwnd};

/// Closes the pop-up menu open on this thread, menu bar menus included;
/// does nothing when none is open.
pub fn close_open_menu() {
    // SAFETY: plain call.
    let _ = unsafe { EndMenu() };
}

/// True while a pop-up menu of this thread is open.
pub fn menu_open() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GUI_POPUPMENUMODE, GUITHREADINFO};
    let mut info = GUITHREADINFO {
        cbSize: u32::try_from(std::mem::size_of::<GUITHREADINFO>()).unwrap_or(0),
        ..Default::default()
    };
    // SAFETY: out struct with its size set.
    unsafe { GetGUIThreadInfo(0, &mut info) }.is_ok() && info.flags.contains(GUI_POPUPMENUMODE)
}

type Later = Vec<(usize, Box<dyn FnOnce()>)>;

thread_local!(static LATER: std::cell::RefCell<Later> = const { std::cell::RefCell::new(Vec::new()) });

/// Runs `f` once from a thread timer after `ms`, in whichever message loop
/// runs then, a menu's included; tests call it.
pub fn run_after(ms: u32, f: Box<dyn FnOnce()>) {
    // SAFETY: a thread timer with a callback; no window.
    let id = unsafe { SetTimer(None, 0, ms, Some(fire)) };
    LATER.with(|l| l.borrow_mut().push((id, f)));
}

unsafe extern "system" fn fire(_: windows::Win32::Foundation::HWND, _: u32, id: usize, _: u32) {
    // SAFETY: the timer was set by run_after on this thread.
    let _ = unsafe { KillTimer(None, id) };
    let f = LATER.with(|l| {
        let mut l = l.borrow_mut();
        l.iter().position(|(i, _)| *i == id).map(|p| l.remove(p).1)
    });
    if let Some(f) = f {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    }
}

/// A menu. A popup built for one context menu is destroyed on drop; a menu
/// bar or a submenu belongs to its window or its parent.
pub struct Menu {
    h: HMENU,
    owned: bool,
}

/// One item as the menu holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemState {
    /// Command id; 0 for a separator or a submenu.
    pub id: u16,
    /// Text, `&` and the tab-separated keys included.
    pub text: String,
    /// Enabled.
    pub enabled: bool,
    /// Checked.
    pub checked: bool,
    /// A bitmap is set.
    pub bitmap: bool,
    /// A submenu hangs off it.
    pub submenu: bool,
}

impl Menu {
    /// A menu bar.
    pub fn bar() -> Menu {
        // SAFETY: plain call.
        Menu {
            h: unsafe { CreateMenu() }.unwrap_or_default(),
            owned: false,
        }
    }

    /// A popup menu, destroyed on drop.
    pub fn popup() -> Menu {
        // SAFETY: plain call.
        Menu {
            h: unsafe { CreatePopupMenu() }.unwrap_or_default(),
            owned: true,
        }
    }

    fn info(mask: MENU_ITEM_MASK) -> MENUITEMINFOW {
        MENUITEMINFOW {
            cbSize: u32::try_from(std::mem::size_of::<MENUITEMINFOW>()).unwrap_or(0),
            fMask: mask,
            ..Default::default()
        }
    }

    fn count(&self) -> u32 {
        // SAFETY: plain call.
        u32::try_from(unsafe { GetMenuItemCount(Some(self.h)) }).unwrap_or(0)
    }

    /// Appends command `id`; a radio item draws a dot when checked.
    pub fn add(&self, id: u16, text: &str, bitmap: Option<&Bitmap>, radio: bool) {
        let mut wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
        let mut info = Menu::info(MIIM_ID | MIIM_STRING | MIIM_FTYPE | MIIM_BITMAP);
        info.wID = u32::from(id);
        info.dwTypeData = PWSTR(wide.as_mut_ptr());
        info.fType = if radio { MFT_RADIOCHECK } else { MFT_STRING };
        info.hbmpItem = bitmap.map(Bitmap::raw).unwrap_or_default();
        // SAFETY: the text buffer outlives the call; the menu copies it.
        let _ = unsafe { InsertMenuItemW(self.h, self.count(), true, &info) };
    }

    /// Appends a separator.
    pub fn separator(&self) {
        // SAFETY: plain call.
        let _ = unsafe { AppendMenuW(self.h, MF_SEPARATOR, 0, None) };
    }

    /// Appends `sub` under `text`; the parent then owns it.
    pub fn add_sub(&self, text: &str, mut sub: Menu) {
        sub.owned = false;
        // SAFETY: the submenu handle passes to this menu.
        let _ = unsafe {
            AppendMenuW(
                self.h,
                MF_POPUP | MF_STRING,
                sub.h.0 as usize,
                &HSTRING::from(text),
            )
        };
    }

    /// Sets the enabled and checked state of command `id`.
    pub fn set_state(&self, id: u16, enabled: bool, checked: Option<bool>) {
        let mut info = Menu::info(MIIM_STATE);
        let mut state = if enabled { MFS_ENABLED } else { MFS_DISABLED };
        if checked == Some(true) {
            state |= MFS_CHECKED;
        }
        info.fState = state;
        // SAFETY: plain call; the item is looked up by id.
        let _ = unsafe { SetMenuItemInfoW(self.h, u32::from(id), false, &info) };
    }

    /// Sets the bitmap of command `id`.
    pub fn set_bitmap(&self, id: u16, bitmap: Option<&Bitmap>) {
        let mut info = Menu::info(MIIM_BITMAP);
        info.hbmpItem = bitmap.map(Bitmap::raw).unwrap_or_default();
        // SAFETY: plain call; the menu keeps the handle, which the caller
        // keeps alive while the menu lives.
        let _ = unsafe { SetMenuItemInfoW(self.h, u32::from(id), false, &info) };
    }

    /// Makes this the menu bar of `hwnd`.
    pub fn attach(&self, hwnd: Hwnd) {
        // SAFETY: the window then owns the bar.
        let _ = unsafe { SetMenu(hwnd.raw(), Some(self.h)) };
    }

    /// Redraws `hwnd`'s menu bar.
    pub fn redraw_bar(hwnd: Hwnd) {
        // SAFETY: plain call.
        let _ = unsafe { DrawMenuBar(hwnd.raw()) };
    }

    /// Opens the popup at screen point `(x, y)` over `owner` and returns
    /// the command chosen. Runs a modal loop until the menu closes.
    pub fn track(&self, owner: Hwnd, x: i32, y: i32) -> Option<u16> {
        // SAFETY: the menu and the owner live for the call.
        let chosen = unsafe {
            TrackPopupMenuEx(
                self.h,
                (TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_LEFTALIGN | TPM_TOPALIGN).0,
                x,
                y,
                owner.raw(),
                None,
            )
        };
        u16::try_from(chosen.0).ok().filter(|id| *id != 0)
    }

    /// Every item, in order; submenus are listed, not entered.
    pub fn items(&self) -> Vec<ItemState> {
        (0..self.count())
            .map(|pos| {
                let mut buf = [0u16; 256];
                let mut info =
                    Menu::info(MIIM_ID | MIIM_STRING | MIIM_STATE | MIIM_SUBMENU | MIIM_BITMAP);
                info.dwTypeData = PWSTR(buf.as_mut_ptr());
                info.cch = u32::try_from(buf.len()).unwrap_or(0);
                // SAFETY: the buffer bounds the text written.
                let _ = unsafe { GetMenuItemInfoW(self.h, pos, true, &mut info) };
                let n = usize::try_from(info.cch).unwrap_or(0).min(buf.len());
                ItemState {
                    id: u16::try_from(info.wID).unwrap_or(0),
                    text: String::from_utf16_lossy(buf.get(..n).unwrap_or_default()),
                    enabled: !info.fState.contains(MFS_DISABLED),
                    checked: info.fState.contains(MFS_CHECKED),
                    bitmap: !info.hbmpItem.is_invalid(),
                    submenu: !info.hSubMenu.is_invalid(),
                }
            })
            .collect()
    }

    /// The submenu at position `pos`.
    pub fn sub(&self, pos: u32) -> Option<Menu> {
        // SAFETY: plain call.
        let h = unsafe { GetSubMenu(self.h, i32::try_from(pos).unwrap_or(-1)) };
        (!h.is_invalid()).then_some(Menu { h, owned: false })
    }

    /// The menu bar of `hwnd`.
    pub fn of(hwnd: Hwnd) -> Option<Menu> {
        // SAFETY: plain call.
        let h = unsafe { GetMenu(hwnd.raw()) };
        (!h.is_invalid()).then_some(Menu { h, owned: false })
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        if self.owned {
            // SAFETY: the popup is owned here.
            let _ = unsafe { DestroyMenu(self.h) };
        }
    }
}

/// One accelerator: a virtual key with modifiers runs command `id`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    /// Virtual key code.
    pub vk: u16,
    /// Ctrl.
    pub ctrl: bool,
    /// Shift.
    pub shift: bool,
    /// Alt.
    pub alt: bool,
    /// Command id.
    pub id: u16,
}

impl Accel {
    /// A table of `keys`.
    pub fn new(keys: &[Key]) -> Option<Accel> {
        let table: Vec<ACCEL> = keys
            .iter()
            .map(|k| {
                let mut flags = FVIRTKEY;
                if k.ctrl {
                    flags |= FCONTROL;
                }
                if k.shift {
                    flags |= FSHIFT;
                }
                if k.alt {
                    flags |= FALT;
                }
                ACCEL {
                    fVirt: flags,
                    key: k.vk,
                    cmd: k.id,
                }
            })
            .collect();
        // SAFETY: the slice lives for the call; the system copies it.
        unsafe { CreateAcceleratorTableW(&table) }
            .ok()
            .map(|table| Accel { table })
    }

    /// The table's keys, read back.
    pub fn keys(&self) -> Vec<Key> {
        // SAFETY: the first call sizes the buffer, the second fills it.
        unsafe {
            let n = CopyAcceleratorTableW(self.table, None);
            let mut out = vec![ACCEL::default(); usize::try_from(n).unwrap_or(0)];
            CopyAcceleratorTableW(self.table, Some(&mut out));
            out.iter()
                .map(|a| Key {
                    vk: a.key,
                    ctrl: a.fVirt.contains(FCONTROL),
                    shift: a.fVirt.contains(FSHIFT),
                    alt: a.fVirt.contains(FALT),
                    id: a.cmd,
                })
                .collect()
        }
    }
}
