//! The file choosers, opening a URL or a folder, showing a file in its
//! folder, and the clipboard.

use std::ffi::c_void;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::UI::Shell::Common::{self, ITEMIDLIST};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, Interface, PCWSTR, w};

use super::window::Hwnd;

/// What a chooser picks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// One existing file.
    Open,
    /// Several existing files.
    OpenMany,
    /// One folder.
    Folder,
    /// A file to write; the chooser asks before replacing one.
    Save,
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

fn item_path(item: &IShellItem) -> Option<PathBuf> {
    // SAFETY: the returned string is freed with CoTaskMemFree after the copy.
    unsafe {
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let text = std::ffi::OsString::from_wide(name.as_wide());
        CoTaskMemFree(Some(name.0 as *const c_void));
        Some(PathBuf::from(text))
    }
}

/// Opens a chooser over `owner` and returns the paths picked; empty when
/// canceled. Runs a modal loop until the chooser closes.
pub fn choose(
    owner: Hwnd,
    title: &str,
    pick: Pick,
    name: Option<&str>,
    types: &[(&str, &str)],
) -> Vec<PathBuf> {
    // SAFETY: COM is initialized on this thread (process::init); the dialog
    // and its results are used within the call.
    let run = || -> windows::core::Result<Vec<PathBuf>> {
        unsafe {
            let dialog: IFileDialog = if pick == Pick::Save {
                CoCreateInstance::<_, IFileSaveDialog>(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?
                    .cast()?
            } else {
                CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?
                    .cast()?
            };
            let mut options = dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR;
            options |= match pick {
                Pick::Open => FOS_FILEMUSTEXIST,
                Pick::OpenMany => FOS_FILEMUSTEXIST | FOS_ALLOWMULTISELECT,
                Pick::Folder => FOS_PICKFOLDERS,
                Pick::Save => FOS_OVERWRITEPROMPT,
            };
            dialog.SetOptions(options)?;
            dialog.SetTitle(&HSTRING::from(title))?;
            if let Some(name) = name {
                dialog.SetFileName(&HSTRING::from(name))?;
            }
            if pick != Pick::Folder && !types.is_empty() {
                // The strings outlive SetFileTypes, which copies them.
                let held: Vec<(HSTRING, HSTRING)> = types
                    .iter()
                    .map(|(n, s)| (HSTRING::from(*n), HSTRING::from(*s)))
                    .collect();
                let specs: Vec<Common::COMDLG_FILTERSPEC> = held
                    .iter()
                    .map(|(n, s)| Common::COMDLG_FILTERSPEC {
                        pszName: PCWSTR(n.as_ptr()),
                        pszSpec: PCWSTR(s.as_ptr()),
                    })
                    .collect();
                dialog.SetFileTypes(&specs)?;
                dialog.SetFileTypeIndex(1)?;
                if let Some(ext) = types
                    .first()
                    .and_then(|(_, s)| s.strip_prefix("*."))
                    .filter(|e| *e != "*")
                {
                    dialog.SetDefaultExtension(&HSTRING::from(ext))?;
                }
            }
            if dialog.Show(Some(owner.raw())).is_err() {
                return Ok(Vec::new());
            }
            if pick == Pick::OpenMany {
                let open: IFileOpenDialog = dialog.cast()?;
                let items = open.GetResults()?;
                let n = items.GetCount()?;
                return Ok((0..n)
                    .filter_map(|i| items.GetItemAt(i).ok())
                    .filter_map(|item| item_path(&item))
                    .collect());
            }
            Ok(item_path(&dialog.GetResult()?).into_iter().collect())
        }
    };
    run().unwrap_or_else(|e| {
        log::warn!("file chooser failed: {e}");
        Vec::new()
    })
}

fn execute(file: &[u16], verb: PCWSTR, asynchronous: bool) -> Result<(), String> {
    let mut mask = SEE_MASK_FLAG_NO_UI;
    if asynchronous {
        mask |= SEE_MASK_ASYNCOK;
    }
    let mut info = SHELLEXECUTEINFOW {
        cbSize: u32::try_from(std::mem::size_of::<SHELLEXECUTEINFOW>()).unwrap_or(0),
        fMask: mask,
        lpVerb: verb,
        lpFile: PCWSTR(file.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: the strings outlive the call.
    unsafe { ShellExecuteExW(&mut info) }.map_err(|e| e.message())
}

/// Opens `url` in the default browser without waiting for it.
pub fn open_url(url: &str) -> Result<(), String> {
    let wide: Vec<u16> = url.encode_utf16().chain([0]).collect();
    execute(&wide, w!("open"), true)
}

/// Opens a file with its default program; the error names a missing one.
pub fn open_file(path: &Path) -> Result<(), String> {
    execute(&wide(path), w!("open"), false)
}

/// Opens `dir` in File Explorer without waiting for it.
pub fn open_folder(dir: &Path) -> Result<(), String> {
    execute(&wide(dir), w!("explore"), true)
}

/// Opens File Explorer on the folder of `file`, with `file` selected.
pub fn show_in_folder(file: &Path) -> Result<(), String> {
    let path = wide(file);
    // SAFETY: the item id list is freed after the call.
    unsafe {
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        SHParseDisplayName(PCWSTR(path.as_ptr()), None, &mut pidl, 0, None)
            .map_err(|e| e.message())?;
        let shown = SHOpenFolderAndSelectItems(pidl, None, 0).map_err(|e| e.message());
        ILFree(Some(pidl));
        shown
    }
}

/// Puts `text` on the clipboard.
pub fn copy_text(owner: Hwnd, text: &str) -> Result<(), String> {
    // Zeroized: Copy Key passes key text.
    let wide = zeroize::Zeroizing::new(text.encode_utf16().chain([0]).collect::<Vec<u16>>());
    let bytes = wide.len().saturating_mul(2);
    // SAFETY: the global block is sized for the text and passes to the
    // clipboard on success, else it is freed; the clipboard is closed on
    // every path.
    unsafe {
        OpenClipboard(Some(owner.raw())).map_err(|e| e.message())?;
        let result = (|| {
            EmptyClipboard().map_err(|e| e.message())?;
            let block: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, bytes).map_err(|e| e.message())?;
            let p = GlobalLock(block).cast::<u16>();
            if p.is_null() {
                let _ = GlobalFree(Some(block));
                return Err("clipboard memory not locked".to_string());
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
            let _ = GlobalUnlock(block);
            SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(block.0)))
                .map(|_| ())
                .map_err(|e| {
                    // The clipboard did not take the block: wipe and free it.
                    let q = GlobalLock(block).cast::<u16>();
                    if !q.is_null() {
                        std::ptr::write_bytes(q, 0, wide.len());
                        let _ = GlobalUnlock(block);
                    }
                    let _ = GlobalFree(Some(block));
                    e.message()
                })
        })();
        let _ = CloseClipboard();
        result
    }
}

/// The clipboard's text; tests read what a command copied.
pub fn clipboard_text(owner: Hwnd) -> Option<String> {
    // SAFETY: the clipboard's block is read while locked and the
    // clipboard closed after.
    unsafe {
        OpenClipboard(Some(owner.raw())).ok()?;
        let text = GetClipboardData(u32::from(CF_UNICODETEXT.0))
            .ok()
            .and_then(|h| {
                let block = HGLOBAL(h.0);
                let p = GlobalLock(block).cast::<u16>();
                if p.is_null() {
                    return None;
                }
                let mut n = 0usize;
                while *p.add(n) != 0 {
                    n = n.saturating_add(1);
                }
                let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
                let _ = GlobalUnlock(block);
                Some(s)
            });
        let _ = CloseClipboard();
        text
    }
}
