//! The Receive window's Allow from row: typed text reaches the controller,
//! an entry that does not parse shows its error at the start of the button
//! column and disables Receive. Every cue text of both programs, the error, the
//! hint labels and the About link read at 4.5:1 or more in Light and Dark, and a
//! cue wider than its field ends in an ellipsis.

use std::time::Duration;

use qconvoy_app::catalog;
use qconvoy_app::enablement::Reason;
use qconvoy_app::keymap::CommandId;
use qconvoy_app::prefs::Theme;
use qconvoy_win::sys::{Hwnd, cue, dark};

use super::harness::*;
use super::layout_cases::rect;

pub const CASES: [(&str, fn()); 4] = [
    (
        "the_allow_row_shows_an_entry_error_and_disables_receive",
        the_allow_row_shows_an_entry_error_and_disables_receive,
    ),
    (
        "every_cue_reads_at_4_5_to_1_in_both_themes",
        every_cue_reads_at_4_5_to_1_in_both_themes,
    ),
    (
        "colored_texts_read_at_4_5_to_1_across_a_theme_switch",
        colored_texts_read_at_4_5_to_1_across_a_theme_switch,
    ),
    (
        "a_long_staging_cue_ends_in_an_ellipsis",
        a_long_staging_cue_ends_in_an_ellipsis,
    ),
];

fn the_allow_row_shows_an_entry_error_and_disables_receive() {
    let f = fixture("allow");
    let (w, frame) = (&f.app.w, &f.app.frame);
    let win = frame.window;
    w.port.set_text(&free_port().to_string());
    let landing = f.dir.path().join("in");
    std::fs::create_dir_all(&landing).unwrap();
    let key = key_file(f.dir.path());
    frame.shell.with("test-fields", |c| {
        c.set_landing(Some(landing.clone()));
        c.set_key_file(Some(key.clone()));
    });
    assert!(pump_until(Duration::from_secs(5), || w.receive.enabled()));
    assert_eq!(w.allow_error.text(), "");
    w.allow.set_text("192.0.2.0/24, 192.0.2.300");
    assert!(pump_until(Duration::from_secs(2), || !w.receive.enabled()));
    let shown = "Not an IP address or prefix: 192.0.2.300";
    assert_eq!(w.allow_error.text(), shown);
    assert_eq!(frame.tips.text(w.allow_error), shown);
    assert_eq!(
        frame.tips.text(w.receive),
        catalog::reason(Reason::AllowInvalid)
    );
    assert_eq!(
        rect(win, w.allow_error).x,
        rect(win, w.browse_landing).x,
        "the error starts the Browse column"
    );
    assert_eq!(
        rect(win, w.allow).x + rect(win, w.allow).w,
        rect(win, w.key).x + rect(win, w.key).w,
        "the Allow from field ends the field column"
    );
    w.allow.set_text("192.0.2.0/24, 2001:db8::/32");
    assert!(pump_until(Duration::from_secs(2), || w.receive.enabled()));
    assert_eq!(w.allow_error.text(), "");
}

/// WCAG relative luminance of `0x00RRGGBB`.
fn relative_luminance(rgb: u32) -> f64 {
    let channel = |shift: u32| {
        let c = f64::from((rgb >> shift) & 0xff) / 255.0;
        if c <= 0.039_28 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
}

/// The WCAG contrast of two `0x00RRGGBB` colors.
pub fn contrast(a: u32, b: u32) -> f64 {
    let (a, b) = (relative_luminance(a), relative_luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The color of most of `pixels`.
pub fn most_common(pixels: &[u32]) -> u32 {
    let mut counts = std::collections::HashMap::new();
    for p in pixels {
        *counts.entry(*p).or_insert(0usize) += 1;
    }
    counts.into_iter().max_by_key(|(_, n)| *n).unwrap().0
}

/// The contrast of `control`'s text: its most common pixel is the background,
/// and the pixel farthest from it in luminance is the text's color.
fn text_contrast(control: Hwnd) -> f64 {
    let (_, pixels) = dark::client_pixels(control).expect("the control draws");
    let field = most_common(&pixels);
    pixels
        .iter()
        .map(|p| contrast(*p, field))
        .fold(1.0, f64::max)
}

/// Asserts each empty edit of `window` with a cue reads at 4.5:1 and
/// returns the cues read.
fn assert_cues(window: Hwnd, what: &str) -> Vec<String> {
    let mut read = Vec::new();
    for edit in window.children() {
        let shown = cue::text(edit);
        if !edit.class().eq_ignore_ascii_case("edit") || shown.is_empty() || !edit.text().is_empty()
        {
            continue;
        }
        let ratio = text_contrast(edit);
        println!("  {what} cue {shown:?}: {ratio:.2}:1");
        assert!(ratio >= 4.5, "{what} cue {shown:?} reads {ratio:.2}:1");
        read.push(shown);
    }
    read
}

fn every_cue_reads_at_4_5_to_1_in_both_themes() {
    for theme in [Theme::Light, Theme::Dark] {
        let f = fixture_with("cue", theme);
        let landing = f.dir.path().join("in");
        std::fs::create_dir_all(&landing).unwrap();
        f.app
            .frame
            .shell
            .with("test-fields", |c| c.set_landing(Some(landing.clone())));
        drain(&f.app.frame);
        let read = assert_cues(f.app.frame.window, &format!("Receive {theme:?}"));
        assert!(
            read.iter().any(|c| c == catalog::ALLOW_ANY),
            "{theme:?}: Allow from read"
        );
        let s = send_fixture_with("cue", theme);
        assert_cues(s.app.frame.window, &format!("Send {theme:?}"));
    }
}

/// The least ratio of ordinary text's contrast to a hint's.
const WEAKER: f64 = 1.5;

/// The error text, the hint labels and the About link, in the same windows
/// through the switches. Under a contrast theme the hints draw as ordinary text.
fn colored_texts_read_at_4_5_to_1_across_a_theme_switch() {
    let f = fixture_with("ink", Theme::Light);
    let (w, frame) = (&f.app.w, &f.app.frame);
    let s = send_fixture_with("ink", Theme::Light);
    w.allow.set_text("192.0.2.300");
    wait_for(|| holds(w.allow_error.text().is_empty(), false, "no entry error"));
    let reads = |control: Hwnd, what: &str| {
        let ratio = text_contrast(control);
        println!("  {what}: {ratio:.2}:1");
        assert!(ratio >= 4.5, "{what} reads {ratio:.2}:1");
        ratio
    };
    let hints = [
        (w.cap, "row limit"),
        (w.no_open, "no-open hint"),
        (s.app.w.hint, "drop hint"),
    ];
    for id in [
        CommandId::ThemeLight,
        CommandId::ThemeDark,
        CommandId::ThemeLight,
    ] {
        f.app.run_command(id);
        drain(frame);
        reads(w.allow_error, &format!("{id:?} error"));
        s.app.run_command(id);
        drain(&s.app.frame);
        let plain = reads(frame.indicator.word, &format!("{id:?} connection word"));
        for (hint, name) in hints {
            let ratio = reads(hint, &format!("{id:?} {name}"));
            assert!(
                plain / ratio >= WEAKER,
                "{id:?} {name} is as strong as text"
            );
        }
        qconvoy_win::theme::simulate_contrast(Some(true));
        let same = hints.map(|(hint, name)| {
            let what = format!("{id:?} {name}, contrast theme");
            (reads(hint, &what) - plain).abs() < 0.1
        });
        qconvoy_win::theme::simulate_contrast(None);
        assert_eq!(same, [true; 3], "{id:?}: hints under a contrast theme");
        f.app.run_command(CommandId::About);
        let opened = || frame.dialogs.borrow().iter().copied().find(|d| d.exists());
        wait_for(|| holds(opened().is_some(), true, "About opened"));
        let about = opened().expect("About opened");
        let link = about
            .children()
            .into_iter()
            .find(|c| c.class().eq_ignore_ascii_case("SysLink"))
            .expect("the project link");
        reads(link, &format!("{id:?} link"));
        about.close();
        drain(frame);
    }
}

fn a_long_staging_cue_ends_in_an_ellipsis() {
    for theme in [Theme::Light, Theme::Dark] {
        let f = fixture_with("cueclip", theme);
        let landing = f.dir.path().join("x".repeat(200));
        f.app
            .frame
            .shell
            .with("test-fields", |c| c.set_landing(Some(landing.clone())));
        let staging = f.app.w.staging;
        wait_for(|| {
            let cue = cue::text(staging);
            holds(
                cue.contains(&"x".repeat(200)),
                true,
                &format!("{theme:?}: cue {cue:?} holding the landing"),
            )?;
            let shown = cue::shown(staging);
            holds(
                shown.ends_with("...") && shown.len() < cue.len(),
                true,
                &format!("{theme:?}: cue drawn as {shown:?} clipped"),
            )
        });
    }
}
