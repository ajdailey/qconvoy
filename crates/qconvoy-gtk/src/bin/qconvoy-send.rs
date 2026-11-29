//! `qconvoy-send`, the GTK 4 Send program; empty on targets other than
//! Linux.

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    qconvoy_gtk::send::run()
}

#[cfg(not(target_os = "linux"))]
fn main() {}
