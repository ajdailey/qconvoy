//! A target without a frontend.

use std::process::ExitCode;

pub fn send() -> ExitCode {
    super::unavailable("qconvoy-send")
}

pub fn receive() -> ExitCode {
    super::unavailable("qconvoy-receive")
}
