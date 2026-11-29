//! `qconvoy-receive`, the GTK 4 Receive program; empty on targets other
//! than Linux.

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    qconvoy_gtk::receive::run()
}

#[cfg(not(target_os = "linux"))]
fn main() {}
