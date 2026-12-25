//! Closed dialogs free their windows.

use std::time::Duration;

use objc2::rc::{Weak, autoreleasepool};
use objc2_app_kit::NSWindow;
use qconvoy_app::keymap::CommandId;
use qconvoy_app::view::Secret;
use qconvoy_mac::sys;

use super::harness::*;

/// Opens of each dialog.
const OPENS: usize = 3;

type Open = Box<dyn Fn(&Fixture)>;

fn windows() -> usize {
    autoreleasepool(|_| sys::app().windows().count())
}

/// Opens a dialog with `open`, closes it, and returns its window, weakly.
fn open_close(f: &Fixture, name: &str, open: &dyn Fn(&Fixture)) -> Weak<NSWindow> {
    autoreleasepool(|_| {
        open(f);
        let s = sheet(&f.app.frame.window).unwrap_or_else(|| panic!("{name} opens"));
        let weak = Weak::from_retained(&s);
        drop(s);
        end_sheets(&f.app.frame.window);
        weak
    })
}

/// Each dialog, opened from its menu command or the function the command
/// runs, then closed, leaves no window behind: the sheet's window is freed
/// and the application's window count is back where it started.
pub fn closed_dialogs_are_freed() {
    let held = held_fetch();
    held.release();
    let fetch = held.clone();
    let f = fixture_with("freed", |s| s.fetch = fetch);
    let cmd = |id: CommandId| -> Open { Box::new(move |f: &Fixture| (f.app.frame.run)(id)) };
    let dialogs: Vec<(&str, Open)> = vec![
        ("About", cmd(CommandId::About)),
        ("Keyboard Shortcuts", cmd(CommandId::KeyboardShortcuts)),
        ("Command Palette", cmd(CommandId::CommandPalette)),
        ("Show Log", cmd(CommandId::ShowLog)),
        ("Manage Profiles", cmd(CommandId::ManageProfiles)),
        ("Command-Line Options", cmd(CommandId::CommandLineOptions)),
        ("Check for Updates", cmd(CommandId::CheckForUpdates)),
        ("Save Profile As", cmd(CommandId::SaveProfileAs)),
        (
            "Preferences",
            Box::new(|f: &Fixture| qconvoy_mac::settings::open(&f.app.frame)),
        ),
        (
            "Show Key",
            Box::new(|f: &Fixture| {
                qconvoy_mac::dialogs::show_key(
                    &f.app.frame.window,
                    Secret(zeroize::Zeroizing::new("mock-key-text".into())),
                );
            }),
        ),
    ];
    let start = windows();
    for (name, open) in &dialogs {
        let weaks: Vec<Weak<NSWindow>> =
            (0..OPENS).map(|_| open_close(&f, name, &**open)).collect();
        let freed = pump_until(Duration::from_secs(30), || {
            autoreleasepool(|_| weaks.iter().all(|w| w.load().is_none())) && windows() == start
        });
        assert!(
            freed,
            "{name}: {} of {OPENS} closed windows alive, {} windows, {start} at the start",
            autoreleasepool(|_| weaks.iter().filter(|w| w.load().is_some()).count()),
            windows()
        );
    }
}
