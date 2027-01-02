//! Win32 tests over real windows, all on the main thread (a window belongs
//! to the thread that made it), so the harness is this `main`. The windows
//! stay hidden. No case sends real input; a case needing the input desktop
//! would be skipped with its reason.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[cfg(windows)]
#[path = "gui/about_cases.rs"]
mod about_cases;
#[cfg(windows)]
#[path = "gui/allow_cases.rs"]
mod allow_cases;
#[cfg(windows)]
#[path = "gui/announce_cases.rs"]
mod announce_cases;
#[cfg(windows)]
#[path = "gui/cap_cases.rs"]
mod cap_cases;
#[cfg(windows)]
#[path = "gui/cases.rs"]
mod cases;
#[cfg(windows)]
#[path = "gui/check_cases.rs"]
mod check_cases;
#[cfg(windows)]
#[path = "gui/edit_cases.rs"]
mod edit_cases;
#[cfg(windows)]
#[path = "gui/focus_cases.rs"]
mod focus_cases;
#[cfg(windows)]
#[path = "gui/harness.rs"]
mod harness;
#[cfg(windows)]
#[path = "gui/icon_cases.rs"]
mod icon_cases;
#[cfg(windows)]
#[path = "gui/indicator_cases.rs"]
mod indicator_cases;
#[cfg(windows)]
#[path = "gui/layout_cases.rs"]
mod layout_cases;
#[cfg(windows)]
#[path = "gui/render_cases.rs"]
mod render_cases;
#[cfg(windows)]
#[path = "gui/send_cases.rs"]
mod send_cases;
#[cfg(windows)]
#[path = "gui/shot_cases.rs"]
mod shot_cases;
#[cfg(windows)]
#[path = "gui/startup_cases.rs"]
mod startup_cases;
#[cfg(windows)]
#[path = "gui/theme_cases.rs"]
mod theme_cases;
#[cfg(windows)]
#[path = "gui/title_cases.rs"]
mod title_cases;
#[cfg(windows)]
#[path = "gui/window_cases.rs"]
mod window_cases;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    cases::main()
}

#[cfg(not(windows))]
fn main() {}
