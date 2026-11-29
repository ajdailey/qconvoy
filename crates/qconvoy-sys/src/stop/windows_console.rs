//! A child process on a pseudoconsole of its own. `ClosePseudoConsole` ends
//! that console, and the console host sends the child CTRL_CLOSE.

#![allow(unsafe_code, reason = "Win32 pseudoconsole and process calls")]

use std::ffi::{OsStr, c_void};
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::time::Duration;

use windows_sys::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::System::Console::{COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
    GetExitCodeProcess, InitializeProcThreadAttributeList, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,
    PROCESS_INFORMATION, STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute,
    WaitForSingleObject,
};

pub(super) struct ConsoleChild {
    process: OwnedHandle,
    console: Console,
}

/// The pseudoconsole, its input pipe and the read side of its output.
struct Console {
    handle: Option<HPCON>,
    input: Option<OwnedHandle>,
    output: Option<File>,
}

impl Console {
    fn close(&mut self) {
        if let Some(handle) = self.handle.take() {
            // SAFETY: a pseudoconsole this value created, closed once.
            unsafe { ClosePseudoConsole(handle) };
        }
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        self.close();
        self.input = None;
    }
}

fn pipe() -> io::Result<(OwnedHandle, OwnedHandle)> {
    let mut read = null_mut();
    let mut write = null_mut();
    // SAFETY: out pointers to locals; default security, not inheritable.
    if unsafe { CreatePipe(&mut read, &mut write, null(), 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: both handles were just created and nothing else owns them.
    Ok(unsafe {
        (
            OwnedHandle::from_raw_handle(read),
            OwnedHandle::from_raw_handle(write),
        )
    })
}

/// `program` and `args` quoted for `CommandLineToArgvW`, NUL-terminated.
fn command_line(program: &Path, args: &[&OsStr]) -> Vec<u16> {
    let mut out = Vec::new();
    for (n, arg) in std::iter::once(program.as_os_str())
        .chain(args.iter().copied())
        .enumerate()
    {
        if n > 0 {
            out.push(u16::from(b' '));
        }
        push_arg(&mut out, arg);
    }
    out.push(0);
    out
}

fn push_arg(out: &mut Vec<u16>, arg: &OsStr) {
    let wide: Vec<u16> = arg.encode_wide().collect();
    let special = |c: &u16| b" \t\"".iter().any(|b| u16::from(*b) == *c);
    if !wide.is_empty() && !wide.iter().any(special) {
        out.extend(wide);
        return;
    }
    let backslash = u16::from(b'\\');
    let quote = u16::from(b'"');
    out.push(quote);
    let mut run = 0usize;
    for c in wide {
        if c == backslash {
            run = run.saturating_add(1);
        } else {
            if c == quote {
                out.extend(std::iter::repeat_n(backslash, run.saturating_add(1)));
            }
            run = 0;
        }
        out.push(c);
    }
    out.extend(std::iter::repeat_n(backslash, run));
    out.push(quote);
}

struct AttributeList(Vec<u64>);

impl AttributeList {
    fn new() -> io::Result<AttributeList> {
        let mut size = 0usize;
        // SAFETY: a size query with a null list; it fails with the size set.
        unsafe { InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut size) };
        let mut list = AttributeList(vec![0; size.div_ceil(8)]);
        // SAFETY: the buffer holds at least `size` bytes, 8-byte aligned.
        if unsafe { InitializeProcThreadAttributeList(list.ptr(), 1, 0, &mut size) } == 0 {
            list.0.clear();
            return Err(io::Error::last_os_error());
        }
        Ok(list)
    }

    fn ptr(&mut self) -> *mut c_void {
        self.0.as_mut_ptr().cast()
    }
}

impl Drop for AttributeList {
    fn drop(&mut self) {
        if !self.0.is_empty() {
            // SAFETY: the list was initialized by `new` and is deleted once.
            unsafe { DeleteProcThreadAttributeList(self.ptr()) };
        }
    }
}

impl ConsoleChild {
    pub(super) fn spawn(program: &Path, args: &[&OsStr]) -> io::Result<ConsoleChild> {
        let (in_read, in_write) = pipe()?;
        let (out_read, out_write) = pipe()?;
        let mut handle: HPCON = 0;
        let size = COORD { X: 120, Y: 40 };
        // SAFETY: two live pipe handles and an out pointer to a local.
        let hr = unsafe {
            CreatePseudoConsole(
                size,
                in_read.as_raw_handle(),
                out_write.as_raw_handle(),
                0,
                &mut handle,
            )
        };
        if hr < 0 {
            return Err(io::Error::other(format!(
                "CreatePseudoConsole failed: {hr:#x}"
            )));
        }
        // The console host holds its own copies of these two.
        drop((in_read, out_write));
        let console = Console {
            handle: Some(handle),
            input: Some(in_write),
            output: Some(File::from(out_read)),
        };
        let process = create(program, args, handle)?;
        Ok(ConsoleChild { process, console })
    }

    pub(super) fn output(&mut self) -> Option<File> {
        self.console.output.take()
    }

    pub(super) fn close_console(&mut self) {
        self.console.close();
    }

    pub(super) fn wait(&mut self, limit: Duration) -> io::Result<Option<u32>> {
        let ms = u32::try_from(limit.as_millis()).unwrap_or(u32::MAX);
        // SAFETY: a live process handle.
        match unsafe { WaitForSingleObject(self.process.as_raw_handle(), ms) } {
            WAIT_OBJECT_0 => {
                let mut code = 0u32;
                // SAFETY: a live process handle and an out pointer to a local.
                if unsafe { GetExitCodeProcess(self.process.as_raw_handle(), &mut code) } == 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(Some(code))
            }
            WAIT_TIMEOUT => Ok(None),
            _ => Err(io::Error::last_os_error()),
        }
    }
}

fn create(program: &Path, args: &[&OsStr], console: HPCON) -> io::Result<OwnedHandle> {
    let mut list = AttributeList::new()?;
    // SAFETY: an initialized list; the attribute value is the pseudoconsole
    // handle itself, which outlives the CreateProcessW call.
    let ok = unsafe {
        UpdateProcThreadAttribute(
            list.ptr(),
            0,
            PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
            console as *const c_void,
            size_of::<HPCON>(),
            null_mut(),
            null(),
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: STARTUPINFOEXW is a plain C struct; all zero is valid.
    let mut info: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    info.StartupInfo.cb = u32::try_from(size_of::<STARTUPINFOEXW>()).unwrap_or(u32::MAX);
    info.lpAttributeList = list.ptr();
    // SAFETY: PROCESS_INFORMATION is a plain C struct; all zero is valid.
    let mut process: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    let mut line = command_line(program, args);
    // SAFETY: a NUL-terminated mutable command line, a startup block whose
    // attribute list is live for the call, and an out pointer to a local.
    let ok = unsafe {
        CreateProcessW(
            null(),
            line.as_mut_ptr(),
            null(),
            null(),
            0,
            EXTENDED_STARTUPINFO_PRESENT,
            null(),
            null(),
            &info.StartupInfo,
            &mut process,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: CreateProcessW returned both handles to this caller.
    let (handle, thread) = unsafe {
        (
            OwnedHandle::from_raw_handle(process.hProcess),
            OwnedHandle::from_raw_handle(process.hThread),
        )
    };
    drop(thread);
    Ok(handle)
}

impl Drop for ConsoleChild {
    /// Ends a child still running; the console closes after it.
    fn drop(&mut self) {
        if matches!(self.wait(Duration::ZERO), Ok(None)) {
            // SAFETY: a live process handle.
            unsafe { TerminateProcess(self.process.as_raw_handle(), 1) };
            let _ = self.wait(Duration::from_secs(10));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_are_quoted_for_command_line_to_argv() {
        let line = command_line(
            Path::new(r"C:\a b\q.exe"),
            &[OsStr::new("x"), OsStr::new(""), OsStr::new(r#"say "hi"\"#)],
        );
        let text = String::from_utf16_lossy(&line[..line.len() - 1]);
        assert_eq!(text, r#""C:\a b\q.exe" x "" "say \"hi\"\\""#);
    }
}
