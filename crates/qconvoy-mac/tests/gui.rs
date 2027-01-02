//! AppKit tests over real windows, all on the main thread (AppKit's rule),
//! so the harness is this `main`. They run in the logged-in session of the
//! macOS CI runners; elsewhere the binary is empty.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[cfg(target_os = "macos")]
#[path = "gui/about_cases.rs"]
mod about_cases;
#[cfg(target_os = "macos")]
#[path = "gui/allow_cases.rs"]
mod allow_cases;
#[cfg(target_os = "macos")]
#[path = "gui/cap_cases.rs"]
mod cap_cases;
#[cfg(target_os = "macos")]
#[path = "gui/cases.rs"]
mod cases;
#[cfg(target_os = "macos")]
#[path = "gui/disabled_icon_cases.rs"]
mod disabled_icon_cases;
#[cfg(target_os = "macos")]
#[path = "gui/harness.rs"]
mod harness;
#[cfg(target_os = "macos")]
#[path = "gui/layout_cases.rs"]
mod layout_cases;
#[cfg(target_os = "macos")]
#[path = "gui/leak_cases.rs"]
mod leak_cases;
#[cfg(target_os = "macos")]
#[path = "gui/placeholder_cases.rs"]
mod placeholder_cases;
#[cfg(target_os = "macos")]
#[path = "gui/plumbing_cases.rs"]
mod plumbing_cases;
#[cfg(target_os = "macos")]
#[path = "gui/receive_cases.rs"]
mod receive_cases;
#[cfg(target_os = "macos")]
#[path = "gui/send_cases.rs"]
mod send_cases;
#[cfg(target_os = "macos")]
#[path = "gui/shot_cases.rs"]
mod shot_cases;

#[cfg(target_os = "macos")]
#[path = "gui/watch_cases.rs"]
mod watch_cases;
#[cfg(target_os = "macos")]
#[path = "gui/zoom_cases.rs"]
mod zoom_cases;

#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    cases::main()
}

#[cfg(not(target_os = "macos"))]
fn main() {}
