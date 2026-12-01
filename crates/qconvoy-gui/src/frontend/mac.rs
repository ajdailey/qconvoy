//! macOS: the AppKit programs.

use std::process::ExitCode;

pub fn send() -> ExitCode {
    qconvoy_mac::send::run()
}

pub fn receive() -> ExitCode {
    qconvoy_mac::receive::run()
}
