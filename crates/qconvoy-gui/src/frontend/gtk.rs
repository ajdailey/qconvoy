//! Linux: the GTK 4 programs.

use std::process::ExitCode;

pub fn send() -> ExitCode {
    qconvoy_gtk::send::run()
}

pub fn receive() -> ExitCode {
    qconvoy_gtk::receive::run()
}
