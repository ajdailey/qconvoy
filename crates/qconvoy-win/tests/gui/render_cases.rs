//! Win32 cases of how controls render their state: every control's enabled
//! state against the controller's, the drop-down selections, disabled
//! button text dimmed under Dark, and a disabled icon-only button drawing
//! its icon and no text.

use qconvoy_app::catalog;
use qconvoy_app::prefs::Theme;
use qconvoy_win::sys::{Hwnd, controls, gdi};

use super::harness::*;

pub const CASES: [(&str, fn()); 2] = [
    (
        "a_disabled_icon_button_draws_its_icon_and_no_text",
        a_disabled_icon_button_draws_its_icon_and_no_text,
    ),
    (
        "buttons_render_the_controllers_enabled_state",
        buttons_render_the_controllers_enabled_state,
    ),
];

/// The brightest pixel, 0 to 255, of the right 60 % of `button`'s inside,
/// where its text draws.
fn text_brightness(button: Hwnd) -> u8 {
    let (w, h, bgra) = gdi::print_window(button).expect("the button prints");
    let mut top = 0u8;
    for y in 4..h - 4 {
        for x in w * 2 / 5..w - 4 {
            let i = usize::try_from((y * w + x) * 4).unwrap();
            top = top.max(bgra[i]).max(bgra[i + 1]).max(bgra[i + 2]);
        }
    }
    top
}

fn buttons_render_the_controllers_enabled_state() {
    for (theme, name) in [(Theme::Light, "light"), (Theme::Dark, "dark")] {
        let f = fixture_with(&format!("enabled-receive-{name}"), theme);
        let frame = &f.app.frame;
        wait_for(|| {
            let states = frame.shell.read(|c| c.controls()).expect("the controller");
            for (control, hwnd) in f.app.w.controls(frame) {
                let (_, want) = states.iter().find(|(c, _)| *c == control).unwrap();
                holds(
                    hwnd.enabled(),
                    want.is_ok(),
                    &format!("Receive {control:?} {name} enabled"),
                )?;
            }
            Ok(())
        });
        // The drop-downs hold a selection; the BMPs show them empty because
        // `WM_PRINT` does not draw a drop-down list's text.
        assert_eq!(controls::selected_item(frame.profiles), Some(0), "{name}");
        assert_eq!(frame.profiles.text(), catalog::NO_PROFILE, "{name}");
        let w = &f.app.w;
        for b in [w.show_in_folder, w.copy_path, w.remove, w.stop] {
            assert!(!b.enabled(), "{} at idle with an empty log", b.text());
        }
        if theme == Theme::Dark {
            let enabled = text_brightness(w.generate_key);
            for b in [
                w.show_in_folder,
                w.copy_path,
                w.remove,
                w.stop,
                w.export_key,
            ] {
                let dim = text_brightness(b);
                println!("  {}: text {dim} against enabled {enabled}", b.text());
                assert!(dim <= 160, "{} disabled text reads {dim}", b.text());
            }
        }
        drop(f);
        let s = send_fixture_with(&format!("enabled-send-{name}"), theme);
        let frame = &s.app.frame;
        wait_for(|| {
            let states = frame.shell.read(|c| c.controls()).expect("the controller");
            for (control, hwnd) in s.app.w.controls(frame) {
                let (_, want) = states.iter().find(|(c, _)| *c == control).unwrap();
                holds(
                    hwnd.enabled(),
                    want.is_ok(),
                    &format!("Send {control:?} {name} enabled"),
                )?;
            }
            Ok(())
        });
        frame.shell.with("test-sessions", |c| c.set_sessions(2));
        let sessions = s.app.w.sessions;
        wait_for(|| {
            holds(
                controls::selected_item(sessions) == Some(1) && sessions.text() == "2",
                true,
                &format!("sessions {name} showing 2"),
            )
        });
    }
}

/// The icon pixels and the disabled-text pixels of `button`'s inside.
fn icon_and_text(button: Hwnd) -> (usize, usize) {
    let (w, h, px) = gdi::print_window(button).expect("the button prints");
    let pixel = |x: i32, y: i32| {
        let i = usize::try_from((y * w + x) * 4).unwrap();
        (px[i], px[i + 1], px[i + 2])
    };
    // The disabled-text color of `sys::buttons`, drawn only on a button
    // that shows text.
    let (mut ink, mut text) = (0, 0);
    let back = pixel(w / 2, 3);
    for y in 3..h - 3 {
        for x in 3..w - 3 {
            let p = pixel(x, y);
            if p == (0x80, 0x80, 0x80) {
                text += 1;
            }
            let d = |a: u8, b: u8| i32::from(a.abs_diff(b));
            if d(p.0, back.0) + d(p.1, back.1) + d(p.2, back.2) > 60 {
                ink += 1;
            }
        }
    }
    (ink, text)
}

fn a_disabled_icon_button_draws_its_icon_and_no_text() {
    for (theme, name) in [(Theme::Light, "light"), (Theme::Dark, "dark")] {
        let f = fixture_with(&format!("icon-button-{name}"), theme);
        let reset = f.app.w.staging_reset;
        assert!(
            !reset.enabled(),
            "the clear button is disabled at the default"
        );
        wait_for(|| {
            let (ink, text) = icon_and_text(reset);
            holds(text == 0, true, &format!("no text drawn {name}: {text}"))?;
            holds(ink >= 6, true, &format!("the icon drawn {name}: {ink}"))
        });
        let (ink, text) = icon_and_text(reset);
        println!("  clear button {name}: {ink} icon pixels, {text} text pixels");
    }
}
