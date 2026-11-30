//! Starts `qconvoy-send` and `qconvoy-receive` on the frontend of the
//! target, chosen once here: GTK 4 (`qconvoy-gtk`) on Linux, Win32
//! (`qconvoy-win`) on Windows. A program without a frontend on the target
//! (macOS until its AppKit programs) prints that it is not available and
//! exits 1.

#![forbid(unsafe_code)]

use std::process::ExitCode;

/// Runs `qconvoy-send`.
pub fn send() -> ExitCode {
    frontend::send()
}

/// Runs `qconvoy-receive`.
pub fn receive() -> ExitCode {
    frontend::receive()
}

#[cfg_attr(target_os = "linux", path = "frontend/gtk.rs")]
#[cfg_attr(windows, path = "frontend/win.rs")]
#[cfg_attr(not(any(target_os = "linux", windows)), path = "frontend/none.rs")]
mod frontend;

/// Prints that `program` has no frontend on this target; exit code 1.
#[cfg_attr(
    any(target_os = "linux", windows),
    allow(dead_code, reason = "every program has a frontend")
)]
fn unavailable(program: &str) -> ExitCode {
    eprintln!("{program}: the desktop program is not yet available on this platform");
    ExitCode::FAILURE
}
