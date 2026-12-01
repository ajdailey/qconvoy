//! macOS: the AppKit programs; `qconvoy-send` until its window.

use std::process::ExitCode;

pub fn send() -> ExitCode {
    super::unavailable("qconvoy-send")
}

pub fn receive() -> ExitCode {
    qconvoy_mac::receive::run()
}
