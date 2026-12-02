//! Help > Licenses with the full third-party text.

use std::time::{Duration, Instant};

use gtk4::prelude::*;
use qconvoy_app::{about, catalog, keymap};

use super::harness::*;
use super::send_cases::fixture;

pub fn licenses_open_inside_the_task_bound() {
    let f = fixture("licenses");
    let title = keymap::display(catalog::LICENSES);
    for run in ["first", "second"] {
        let t = Instant::now();
        qconvoy_gtk::dialogs::text_window(&f.app.frame.window, &title, &about::licenses());
        let open = t.elapsed();
        let turn = slowest_turn(Duration::from_millis(400));
        let w = toplevel(&title).unwrap();
        println!("gui: {run} Licenses open {open:?}, longest turn after it {turn:?}");
        if !cfg!(debug_assertions) {
            assert!(
                open.max(turn) < TASK_BOUND,
                "Licenses took {:?}",
                open.max(turn)
            );
        }
        w.close();
        pump(Duration::from_millis(50));
    }
}
