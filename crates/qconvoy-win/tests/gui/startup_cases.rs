//! Win32 cases of the startup command line: a rejected one reaches the
//! error box seam with the stderr text, an accepted one shows nothing.

use std::cell::RefCell;
use std::ffi::OsString;

use qconvoy_app::keymap::Program;
use qconvoy_app::{catalog, launch, logs};
use qconvoy_win::frame::{self, Notice};

use super::harness::*;

pub const CASES: [(&str, fn()); 2] = [
    (
        "a_rejected_command_line_shows_the_error_and_usage",
        a_rejected_command_line_shows_the_error_and_usage,
    ),
    (
        "an_accepted_command_line_shows_nothing",
        an_accepted_command_line_shows_nothing,
    ),
];

/// Records each notice instead of showing a box.
#[derive(Default)]
struct Recorder(RefCell<Vec<(String, String)>>);

impl Notice for Recorder {
    fn show(&self, title: &str, text: &str) {
        self.0
            .borrow_mut()
            .push((title.to_string(), text.to_string()));
    }
}

fn a_rejected_command_line_shows_the_error_and_usage() {
    let dir = TempDir::new("startup-bad");
    for program in [Program::Send, Program::Receive] {
        for bad in [&["--debug"][..], &["--settings"], &["\u{1b}[2J"]] {
            let args = || bad.iter().map(OsString::from);
            let notice = Recorder::default();
            assert!(frame::start(program, args(), dir.path(), &notice).is_none());
            let name = logs::program_name(program);
            let stderr = launch::resolve(name, args(), dir.path()).unwrap_err();
            let shown = notice.0.into_inner();
            assert_eq!(
                shown,
                vec![(catalog::title(program).to_string(), stderr)],
                "{bad:?}"
            );
            let text = &shown[0].1;
            assert!(text.contains(&launch::usage(name)), "{text}");
            assert!(!text.contains('\u{1b}'), "{text}");
        }
    }
}

fn an_accepted_command_line_shows_nothing() {
    let dir = TempDir::new("startup-good");
    let args = [OsString::from("--settings"), dir.path().into()];
    let notice = Recorder::default();
    let settings = frame::start(Program::Send, args, dir.path(), &notice).unwrap();
    assert_eq!(settings.dir, dir.path());
    assert!(notice.0.into_inner().is_empty());
}
