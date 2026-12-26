//! About against `layout.md` "About (both programs)", and the Licenses
//! open.

use std::time::{Duration, Instant};

use objc2_app_kit::{NSFontDescriptorSymbolicTraits, NSImageView, NSTextField, NSWindow};
use qconvoy_app::about::{self, PROJECT_URL};
use qconvoy_app::catalog;
use qconvoy_app::keymap::{self, CommandId};
use qconvoy_mac::widgets::{self, BODY, frame};

use super::harness::*;
use super::plumbing_cases::{button, find};

/// Alignment rectangles agree to within this many points.
const SLACK: f64 = 1.0;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= SLACK
}

/// Checks the open About sheet `s` at the current zoom.
fn check(s: &NSWindow, what: &str) {
    let u = widgets::unit();
    let icon = find::<NSImageView>(s)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("{what}: no icon"));
    let (ix, iy, iw, _) = frame(&icon);
    assert!(close(ix, 2.0 * u), "{what}: icon at the margin, x {ix}");
    assert!(close(iw, widgets::scaled(48.0)), "{what}: icon {iw} wide");
    // The sheet's own labels: a button draws its title in a text field of
    // its own.
    let content = s
        .contentView()
        .unwrap_or_else(|| panic!("{what}: no content"));
    let texts: Vec<_> = content
        .subviews()
        .iter()
        .filter_map(|v| v.downcast::<NSTextField>().ok())
        .collect();
    let all: Vec<_> = texts.iter().map(|t| (text(t), frame(t))).collect();
    let title = texts
        .iter()
        .find(|t| text(t) == s.title().to_string())
        .unwrap_or_else(|| panic!("{what}: no title among {all:?}"));
    let (tx, ty, _, _) = frame(title);
    assert!(
        tx > ix + iw,
        "{what}: title at {tx}, right of the icon; {all:?}"
    );
    assert!(close(ty, iy), "{what}: title top {ty}, icon top {iy}");
    for t in &texts {
        assert!(
            close(frame(t).0, tx),
            "{what}: {:?} left edge {}, title's {tx}",
            text(t),
            frame(t).0
        );
    }
    let link = button(s, PROJECT_URL);
    assert!(close(frame(&link).0, tx), "{what}: link left aligned");
    let font = title.font().unwrap_or_else(|| panic!("{what}: title font"));
    assert!(
        font.fontDescriptor()
            .symbolicTraits()
            .contains(NSFontDescriptorSymbolicTraits::TraitBold),
        "{what}: the title is bold"
    );
    let body = texts
        .iter()
        .find(|t| text(t) == catalog::ABOUT_COPYRIGHT)
        .and_then(|t| t.font())
        .unwrap_or_else(|| panic!("{what}: no copyright line"));
    assert!(
        close(body.pointSize(), widgets::scaled(BODY)),
        "{what}: body {}",
        body.pointSize()
    );
    assert!(
        close(font.pointSize(), widgets::scaled(BODY + 3.0)),
        "{what}: title {}, body {}",
        font.pointSize(),
        body.pointSize()
    );
}

fn open(run: &dyn Fn(CommandId), window: &NSWindow, what: &str) {
    run(CommandId::About);
    let s = sheet(window).unwrap_or_else(|| panic!("{what}: About opens"));
    check(&s, what);
    end_sheets(window);
}

pub fn about_lays_out_the_icon_beside_its_column() {
    let f = fixture("about-layout");
    open(&*f.app.frame.run, &f.app.frame.window, "Receive 100 %");
    for _ in 0..3 {
        (f.app.frame.run)(CommandId::ZoomIn);
    }
    wait_zoom(150);
    open(&*f.app.frame.run, &f.app.frame.window, "Receive 150 %");
    (f.app.frame.run)(CommandId::ZoomReset);
    drop(f);
    let f = send_fixture("send-about-layout");
    open(&*f.app.frame.run, &f.app.frame.window, "Send 100 %");
}

/// The open and the run loop turns after it, with the full third-party
/// text; the bound is asserted in a release build.
pub fn licenses_open_inside_the_task_bound() {
    let f = fixture("licenses");
    let window = &f.app.frame.window;
    let title = keymap::display(catalog::LICENSES);
    for run in ["first", "second"] {
        let t = Instant::now();
        let _sheet = qconvoy_mac::dialogs::text_window(window, &title, &about::licenses());
        let open = t.elapsed();
        let turn = slowest_turn(Duration::from_millis(400));
        assert!(sheet(window).is_some(), "{run}: Licenses opens");
        println!("gui: {run} Licenses open {open:?}, longest turn after it {turn:?}");
        if !cfg!(debug_assertions) {
            let took = open.max(turn);
            assert!(
                took < TASK_BOUND,
                "Licenses took {took:?}: open {open:?}, longest turn {turn:?}"
            );
        }
        end_sheets(window);
    }
}
