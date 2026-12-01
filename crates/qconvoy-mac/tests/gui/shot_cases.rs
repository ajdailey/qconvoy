//! Screenshots of every Receive window and dialog in Light and Dark, written
//! to `QCONVOY_SHOTS/macos` for the CI artifact. Each one must draw.

use std::time::Duration;

use objc2_app_kit::NSWindow;
use qconvoy_app::keymap::CommandId;
use qconvoy_mac::sys;

use super::harness::*;

fn shoot(window: &NSWindow, name: &str) {
    let png = window.contentView().and_then(|v| sys::snapshot(&v));
    assert!(png.as_ref().is_some_and(|p| p.len() > 100), "{name} draws");
    save_shot(name, png);
}

pub fn every_window_in_both_themes() {
    let held = held_fetch();
    held.release();
    let fetch = held.clone();
    let f = fixture_with("shots", |s| s.fetch = fetch);
    for (theme, tag) in [
        (CommandId::ThemeLight, "light"),
        (CommandId::ThemeDark, "dark"),
    ] {
        (f.app.frame.run)(theme);
        pump(Duration::from_millis(200));
        shoot(&f.app.frame.window, &format!("receive-{tag}"));
        for (id, name) in [
            (CommandId::About, "about"),
            (CommandId::KeyboardShortcuts, "shortcuts"),
            (CommandId::CommandPalette, "palette"),
            (CommandId::ShowLog, "log"),
            (CommandId::ManageProfiles, "manage"),
            (CommandId::CommandLineOptions, "command-line"),
            (CommandId::CheckForUpdates, "update"),
            (CommandId::SaveProfileAs, "save-as"),
        ] {
            (f.app.frame.run)(id);
            let s = sheet(&f.app.frame.window).unwrap_or_else(|| panic!("{name} opens"));
            pump(Duration::from_millis(200));
            shoot(&s, &format!("{name}-{tag}"));
            end_sheets(&f.app.frame.window);
        }
        qconvoy_mac::settings::open(&f.app.frame);
        let s = sheet(&f.app.frame.window).expect("Settings opens");
        pump(Duration::from_millis(200));
        shoot(&s, &format!("settings-{tag}"));
        end_sheets(&f.app.frame.window);
    }
    (f.app.frame.run)(CommandId::ThemeSystem);
}
