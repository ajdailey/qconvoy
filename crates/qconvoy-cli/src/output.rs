//! The standard streams: result lines on stdout, messages on stderr. Every
//! write to either goes through this module, enforced by clippy
//! `disallowed_methods` on `std::io::stdout` and `std::io::stderr`. A closed
//! stream is ignored.

#![allow(
    clippy::disallowed_methods,
    reason = "the one module that writes the standard streams"
)]

use std::io::{self, Write};

/// Writes `bytes` to stdout and flushes.
pub fn out(bytes: &[u8]) {
    let mut out = io::stdout().lock();
    let _ = out.write_all(bytes);
    let _ = out.flush();
}

/// Writes `text` and a line ending to stdout in one write.
pub fn out_line(text: &str) {
    out(format!("{text}\n").as_bytes());
}

/// Writes `bytes` to stderr.
pub fn err(bytes: &[u8]) {
    let _ = io::stderr().lock().write_all(bytes);
}

/// Writes `text` and a line ending to stderr in one write.
pub fn err_line(text: &str) {
    err(format!("{text}\n").as_bytes());
}

/// Flushes stderr.
pub fn flush_err() {
    let _ = io::stderr().flush();
}
