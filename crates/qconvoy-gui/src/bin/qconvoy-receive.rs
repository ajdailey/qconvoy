//! `qconvoy-receive`, the desktop Receive program.

// No console window on Windows.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    qconvoy_gui::receive()
}
