//! Windows: the Win32 programs.

use std::process::ExitCode;

pub fn send() -> ExitCode {
    qconvoy_win::send::run()
}

pub fn receive() -> ExitCode {
    qconvoy_win::receive::run()
}
