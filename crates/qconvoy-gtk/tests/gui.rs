//! GTK tests over real windows, all on the main thread (GTK's rule), so the
//! harness is this `main`. Run under `xvfb-run -a`; on X11 the tests ask for
//! the X11 backend, so no window opens on a Wayland desktop. Without a
//! display every case is skipped with that reason.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[cfg(target_os = "linux")]
#[path = "gui/about_cases.rs"]
mod about_cases;
#[cfg(target_os = "linux")]
#[path = "gui/allow_cases.rs"]
mod allow_cases;
#[cfg(target_os = "linux")]
#[path = "gui/cap_cases.rs"]
mod cap_cases;
#[cfg(target_os = "linux")]
#[path = "gui/cases.rs"]
mod cases;
#[cfg(target_os = "linux")]
#[path = "gui/focus_cases.rs"]
mod focus_cases;
#[cfg(target_os = "linux")]
#[path = "gui/harness.rs"]
mod harness;
#[cfg(target_os = "linux")]
#[path = "gui/indicator_cases.rs"]
mod indicator_cases;
#[cfg(target_os = "linux")]
#[path = "gui/layout_cases.rs"]
mod layout_cases;
#[cfg(target_os = "linux")]
#[path = "gui/receive_cases.rs"]
mod receive_cases;
#[cfg(target_os = "linux")]
#[path = "gui/send_cases.rs"]
mod send_cases;

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    cases::main()
}

#[cfg(not(target_os = "linux"))]
fn main() {}
