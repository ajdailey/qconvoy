//! The About open, timed by part. Runs first, so the parts that pay a
//! one-time cost in the process pay it here.

use std::time::{Duration, Instant};

use qconvoy_app::about::About;
use qconvoy_app::keymap::Program;
use qconvoy_core::settings::{Mode, Settings};
use qconvoy_win::form::Dialog;
use qconvoy_win::icons;
use qconvoy_win::sys::controls::Kind;

use super::harness::*;

pub const CASES: [(&str, fn()); 1] = [(
    "about_opens_inside_the_task_bound",
    about_opens_inside_the_task_bound,
)];

fn timed<T>(what: &str, f: impl FnOnce() -> T) -> T {
    let t = Instant::now();
    let out = f();
    println!("  {what}: {} ms", t.elapsed().as_millis());
    out
}

fn about_opens_inside_the_task_bound() {
    let f = fixture("about-parts");
    let frame = &f.app.frame;
    let settings = Settings {
        mode: Mode::Explicit,
        dir: f.dir.path().join("settings"),
        install_dir: f.dir.path().to_path_buf(),
    };
    let model = About::new(Program::Receive, &settings, &qconvoy_win::frame::runtime());
    for run in ["first", "second"] {
        let side = 64;
        timed(&format!("{run}: light program icon at {side} px"), || {
            icons::app_icon(Program::Receive, true, side)
        });
        let d = timed(&format!("{run}: dialog"), || {
            Dialog::new(frame.window, "About", false, frame.look())
        });
        timed(&format!("{run}: link, memo, buttons"), || {
            d.add(Kind::Link, 100, "<a>link</a>");
            d.add(Kind::Memo, 101, "facts");
            d.add(Kind::Button, 102, "Close");
        });
        d.hwnd.close();
        pump(Duration::from_millis(20));
        let before = stalls().len();
        timed(&format!("{run}: About"), || {
            let _parts = qconvoy_app::parts::begin("about-case");
            qconvoy_win::about::about(frame, &model);
        });
        let opened: Vec<_> = frame
            .dialogs
            .borrow()
            .iter()
            .copied()
            .filter(|d| d.exists())
            .collect();
        assert!(!opened.is_empty(), "About opened");
        for d in opened {
            d.close();
        }
        pump(Duration::from_millis(20));
        let s: Vec<String> = stalls().into_iter().skip(before).collect();
        println!("  {run}: UI tasks past the bound: {s:#?}");
    }
}
