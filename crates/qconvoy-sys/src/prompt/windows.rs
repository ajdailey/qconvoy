//! `CONIN$` with `ENABLE_ECHO_INPUT` cleared through the console mode.

#![allow(unsafe_code, reason = "Win32 console calls")]

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::io::AsRawHandle;

use windows_sys::Win32::System::Console::{
    CONSOLE_MODE, ENABLE_ECHO_INPUT, ENABLE_LINE_INPUT, GetConsoleMode, SetConsoleMode,
};

use zeroize::Zeroizing;

use super::{CHUNK, MAX_LINE, finish, line_buffer, too_long};

/// Restores the saved console mode when dropped.
struct EchoOff<'a> {
    input: &'a File,
    saved: CONSOLE_MODE,
}

impl Drop for EchoOff<'_> {
    fn drop(&mut self) {
        // SAFETY: the handle belongs to `input`, which outlives this guard.
        unsafe { SetConsoleMode(self.input.as_raw_handle(), self.saved) };
        if let Ok(mut out) = OpenOptions::new().write(true).open("CONOUT$") {
            let _ = out.write_all(b"\r\n");
        }
    }
}

pub(super) fn read_hidden(
    prompt: &str,
    canceled: &mut dyn FnMut() -> bool,
) -> io::Result<Option<Zeroizing<String>>> {
    let Ok(input) = OpenOptions::new().read(true).write(true).open("CONIN$") else {
        return Ok(None);
    };
    let mut saved: CONSOLE_MODE = 0;
    // SAFETY: the handle belongs to `input`, which is open for the call;
    // `saved` is a valid out pointer.
    if unsafe { GetConsoleMode(input.as_raw_handle(), &mut saved) } == 0 {
        return Ok(None);
    }
    if canceled() {
        return Err(io::ErrorKind::Interrupted.into());
    }
    let mut out = OpenOptions::new().write(true).open("CONOUT$")?;
    out.write_all(prompt.as_bytes())?;
    let quiet = (saved & !ENABLE_ECHO_INPUT) | ENABLE_LINE_INPUT;
    // SAFETY: as above; the mode is a plain value.
    if unsafe { SetConsoleMode(input.as_raw_handle(), quiet) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let restore = EchoOff {
        input: &input,
        saved,
    };
    // Read directly, not through a BufReader, whose buffer is not zeroized.
    // In line-input mode each read returns at most one line.
    let mut line = line_buffer();
    let mut chunk = Zeroizing::new([0u8; CHUNK]);
    loop {
        let n = (&input).read(&mut chunk[..])?;
        line.extend_from_slice(chunk.get(..n).unwrap_or_default());
        if n == 0 || line.len() > MAX_LINE || line.contains(&b'\n') {
            break;
        }
    }
    drop(restore);
    if canceled() {
        return Err(io::ErrorKind::Interrupted.into());
    }
    if line.len() > MAX_LINE {
        return Err(too_long());
    }
    finish(line).map(Some)
}
