//! Windows: the Win32 programs. `qconvoy-send` has no Win32 window yet.

use std::process::ExitCode;

pub fn send() -> ExitCode {
    super::unavailable("qconvoy-send")
}

pub fn receive() -> ExitCode {
    qconvoy_win::receive::run()
}
