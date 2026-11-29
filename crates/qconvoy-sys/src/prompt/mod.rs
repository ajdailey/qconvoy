//! A prompt on the controlling terminal that reads one line without echo.

use std::io;

use zeroize::{Zeroize, Zeroizing};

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
/// Every buffer that held the line is zeroized, and so is the returned text
/// on drop.
pub fn read_hidden(
    prompt: &str,
    canceled: &mut dyn FnMut() -> bool,
) -> io::Result<Option<Zeroizing<String>>> {
    imp::read_hidden(prompt, canceled)
}

/// A line buffer that does not reallocate while it holds at most
/// [`MAX_LINE`] bytes plus one read chunk, and is zeroized on drop.
fn line_buffer() -> Zeroizing<Vec<u8>> {
    Zeroizing::new(Vec::with_capacity(MAX_LINE + CHUNK))
}

/// Bytes read from the terminal at a time.
const CHUNK: usize = 256;

fn finish(mut line: Zeroizing<Vec<u8>>) -> io::Result<Zeroizing<String>> {
    while matches!(line.last(), Some(b'\n' | b'\r')) {
        line.pop();
    }
    match String::from_utf8(std::mem::take(&mut *line)) {
        Ok(text) => Ok(Zeroizing::new(text)),
        Err(e) => {
            e.into_bytes().zeroize();
            Err(io::Error::new(io::ErrorKind::InvalidData, "not UTF-8"))
        }
    }
}

fn too_long() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("line longer than {MAX_LINE} bytes"),
    )
}
