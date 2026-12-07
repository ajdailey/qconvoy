//! Files and folders dropped from another program: an OLE `IDropTarget` on
//! a window, reading the `CF_HDROP` list.
//!
//! [`register`] puts a [`DropHandler`] behind a window; OLE calls it on the
//! UI thread from the message loop while a drag from Explorer or another
//! program is over the window. [`revoke`] removes it, and must run before
//! the window is destroyed.
//!
//! `#[implement]` requires a `Send + Sync` object, so the COM object holds
//! only the window handle; the handler stays in this thread's registry, and
//! a call on any other thread finds no handler and refuses the drop.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::{GlobalFree, HGLOBAL, POINT, POINTL};
use windows::Win32::System::Com::{
    DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, TYMED_HGLOBAL,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalUnlock,
};
use windows::Win32::System::Ole::{
    CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl,
    OleInitialize, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DROPFILES, DragQueryFileW, HDROP, SHCreateDataObject};
use windows_core::{BOOL, Ref, implement};

use super::window::Hwnd;

/// The most paths one drop reads; the rest are ignored.
pub const MAX_PATHS: u32 = 100_000;

/// What a window does with a drag from another program. Points are in
/// screen pixels.
pub trait DropHandler {
    /// The drag entered or moved to `(x, y)`; true accepts a copy there.
    fn over(&self, x: i32, y: i32) -> bool;
    /// The drag left the window or was canceled.
    fn leave(&self);
    /// `paths` were dropped at `(x, y)`.
    fn dropped(&self, paths: Vec<PathBuf>, x: i32, y: i32);
}

#[implement(IDropTarget)]
struct Target {
    hwnd: Hwnd,
    has_files: AtomicBool,
}

impl Target {
    /// The handler registered for this window on the calling thread.
    fn handler(&self) -> Option<Rc<dyn DropHandler>> {
        TARGETS
            .try_with(|t| {
                let t = t.try_borrow().ok()?;
                t.get(&self.hwnd).map(|r| Rc::clone(&r.handler))
            })
            .ok()
            .flatten()
    }
}

/// A window's registered drop target and its handler.
struct Registered {
    target: IDropTarget,
    handler: Rc<dyn DropHandler>,
}

fn effect(out: *mut DROPEFFECT, accept: bool) {
    if !out.is_null() {
        let e = if accept {
            DROPEFFECT_COPY
        } else {
            DROPEFFECT_NONE
        };
        // SAFETY: OLE passes a writable effect pointer; null is checked.
        unsafe { *out = e };
    }
}

fn hdrop_format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

/// The paths of a `CF_HDROP` list, at most [`MAX_PATHS`].
fn paths(data: &IDataObject) -> Vec<PathBuf> {
    let format = hdrop_format();
    // SAFETY: the medium is released after the list is read; DragQueryFileW
    // writes within the buffer it is given.
    unsafe {
        let Ok(mut medium) = data.GetData(&format) else {
            return Vec::new();
        };
        // The source chooses the medium; only a global block is a list.
        if medium.tymed != TYMED_HGLOBAL.0 as u32 {
            ReleaseStgMedium(&mut medium);
            return Vec::new();
        }
        let drop = HDROP(medium.u.hGlobal.0);
        let n = DragQueryFileW(drop, u32::MAX, None).min(MAX_PATHS);
        let mut out = Vec::new();
        for i in 0..n {
            let len = usize::try_from(DragQueryFileW(drop, i, None)).unwrap_or(0);
            let mut buf = vec![0u16; len.saturating_add(1)];
            let got = usize::try_from(DragQueryFileW(drop, i, Some(&mut buf))).unwrap_or(0);
            if let Some(name) = buf.get(..got).filter(|b| !b.is_empty()) {
                out.push(PathBuf::from(OsString::from_wide(name)));
            }
        }
        ReleaseStgMedium(&mut medium);
        out
    }
}

fn has_files(data: Option<&IDataObject>) -> bool {
    let format = hdrop_format();
    // SAFETY: QueryGetData reads the format only.
    data.is_some_and(|d| unsafe { d.QueryGetData(&format) }.is_ok())
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        out: *mut DROPEFFECT,
    ) -> windows_core::Result<()> {
        let files = has_files(data.as_ref());
        self.has_files.store(files, Ordering::Relaxed);
        let accept = files && self.handler().is_some_and(|h| h.over(pt.x, pt.y));
        effect(out, accept);
        Ok(())
    }

    fn DragOver(
        &self,
        _keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        out: *mut DROPEFFECT,
    ) -> windows_core::Result<()> {
        let accept = self.has_files.load(Ordering::Relaxed)
            && self.handler().is_some_and(|h| h.over(pt.x, pt.y));
        effect(out, accept);
        Ok(())
    }

    fn DragLeave(&self) -> windows_core::Result<()> {
        if let Some(h) = self.handler() {
            h.leave();
        }
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        out: *mut DROPEFFECT,
    ) -> windows_core::Result<()> {
        let Some(h) = self.handler() else {
            effect(out, false);
            return Ok(());
        };
        h.leave();
        let found = data.as_ref().map(paths).unwrap_or_default();
        effect(out, !found.is_empty());
        if !found.is_empty() {
            h.dropped(found, pt.x, pt.y);
        }
        Ok(())
    }
}

thread_local! {
    static TARGETS: RefCell<HashMap<Hwnd, Registered>> = RefCell::new(HashMap::new());
}

/// Makes `hwnd` a drop target for files and folders, handled by `handler`.
pub fn register(hwnd: Hwnd, handler: Rc<dyn DropHandler>) -> Result<(), String> {
    let target: IDropTarget = Target {
        hwnd,
        has_files: AtomicBool::new(false),
    }
    .into();
    // SAFETY: OLE is initialized on this STA thread first; the window is
    // this thread's.
    unsafe {
        let _ = OleInitialize(None);
        RegisterDragDrop(hwnd.raw(), &target).map_err(|e| e.message())?;
    }
    TARGETS.with(|t| t.borrow_mut().insert(hwnd, Registered { target, handler }));
    Ok(())
}

/// Removes the drop target of `hwnd`; call before it is destroyed.
pub fn revoke(hwnd: Hwnd) {
    let removed = TARGETS.with(|t| t.borrow_mut().remove(&hwnd));
    if removed.is_some() {
        // SAFETY: the window was registered on this thread.
        let _ = unsafe { RevokeDragDrop(hwnd.raw()) };
    }
}

/// True while `hwnd` has a drop target from [`register`].
pub fn registered(hwnd: Hwnd) -> bool {
    TARGETS.with(|t| t.borrow().contains_key(&hwnd))
}

/// A data object holding `paths` as a `CF_HDROP` list.
fn file_list(paths: &[PathBuf]) -> Option<IDataObject> {
    let mut wide: Vec<u16> = Vec::new();
    for p in paths {
        wide.extend(p.as_os_str().encode_wide());
        wide.push(0);
    }
    wide.push(0);
    let head = std::mem::size_of::<DROPFILES>();
    let bytes = head.saturating_add(wide.len().saturating_mul(2));
    // SAFETY: the block is sized for the header and the list; on success
    // the data object takes it, else it is freed.
    unsafe {
        let data: IDataObject = SHCreateDataObject(None, None, None).ok()?;
        let block: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes).ok()?;
        let p = GlobalLock(block).cast::<u8>();
        if p.is_null() {
            let _ = GlobalFree(Some(block));
            return None;
        }
        let header = DROPFILES {
            pFiles: u32::try_from(head).unwrap_or(0),
            pt: POINT::default(),
            fNC: BOOL(0),
            fWide: BOOL(1),
        };
        std::ptr::write_unaligned(p.cast::<DROPFILES>(), header);
        std::ptr::copy_nonoverlapping(wide.as_ptr(), p.add(head).cast::<u16>(), wide.len());
        let _ = GlobalUnlock(block);
        let medium = STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: windows::Win32::System::Com::STGMEDIUM_0 { hGlobal: block },
            pUnkForRelease: std::mem::ManuallyDrop::new(None),
        };
        let format = hdrop_format();
        if data.SetData(&format, &medium, true).is_err() {
            let _ = GlobalFree(Some(block));
            return None;
        }
        Some(data)
    }
}

/// Drags `paths` over `hwnd`'s drop target at the screen point `(x, y)`
/// and drops them, through the target's COM interface as OLE calls it;
/// false when `hwnd` has no target or the drop was refused.
pub fn simulate(hwnd: Hwnd, paths: &[PathBuf], x: i32, y: i32) -> bool {
    let Some(target) = TARGETS.with(|t| t.borrow().get(&hwnd).map(|r| r.target.clone())) else {
        return false;
    };
    let Some(data) = file_list(paths) else {
        return false;
    };
    let pt = POINTL { x, y };
    let mut e = DROPEFFECT_COPY;
    // SAFETY: plain COM calls with valid pointers.
    unsafe {
        let keys = MODIFIERKEYS_FLAGS(0);
        if target.DragEnter(&data, keys, pt, &mut e).is_err()
            || target.DragOver(keys, pt, &mut e).is_err()
            || e != DROPEFFECT_COPY
        {
            let _ = target.DragLeave();
            return false;
        }
        target.Drop(&data, keys, pt, &mut e).is_ok() && e == DROPEFFECT_COPY
    }
}
