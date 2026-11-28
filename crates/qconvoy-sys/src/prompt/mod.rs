//! A prompt on the controlling terminal that reads one line without echo.

use std::io;

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix as imp;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as imp;

/// The longest line read, in bytes; a longer line is `InvalidData`.
pub const MAX_LINE: usize = 4096;

/// Writes `prompt` to the terminal and reads one line with echo off, without
/// its line ending. `Ok(None)` when the process has no terminal. Echo is
/// restored on every return. `canceled` is polled while waiting, every 50 ms
/// on Unix and before and after the read on Windows, where the read itself
/// cannot be interrupted; once it returns true the call is `Interrupted`.
pub fn read_hidden(prompt: &str, canceled: &mut dyn FnMut() -> bool) -> io::Result<Option<String>> {
    imp::read_hidden(prompt, canceled)
}

fn finish(mut line: Vec<u8>) -> io::Result<String> {
    while matches!(line.last(), Some(b'\n' | b'\r')) {
        line.pop();
    }
    String::from_utf8(line).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "not UTF-8"))
}

fn too_long() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("line longer than {MAX_LINE} bytes"),
    )
}
