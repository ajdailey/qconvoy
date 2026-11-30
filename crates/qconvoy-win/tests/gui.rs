//! Win32 tests over real windows, all on the main thread (a window belongs
//! to the thread that made it), so the harness is this `main`. The windows
//! stay hidden. No case sends real input; a case needing the input desktop
//! would be skipped with its reason.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[cfg(windows)]
#[path = "gui/cases.rs"]
mod cases;
#[cfg(windows)]
#[path = "gui/harness.rs"]
mod harness;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    cases::main()
}

#[cfg(not(windows))]
fn main() {}
