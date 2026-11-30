//! A target without a frontend: macOS until its AppKit programs.

use std::process::ExitCode;

pub fn send() -> ExitCode {
    super::unavailable("qconvoy-send")
}

pub fn receive() -> ExitCode {
    super::unavailable("qconvoy-receive")
}
