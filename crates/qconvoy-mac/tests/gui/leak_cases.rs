//! Closed dialogs free their windows, tables and zoomed controls.

use std::time::Duration;

use objc2::rc::{Weak, autoreleasepool};
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSTableView, NSWindow};
use qconvoy_app::keymap::CommandId;
use qconvoy_app::view::Secret;
use qconvoy_mac::{sys, widgets};

use super::harness::*;
use super::plumbing_cases::find;

/// Opens of each dialog.
const OPENS: usize = 3;

type Open = Box<dyn Fn(&Fixture)>;

/// The application's windows of class `NSWindow`, the only one QConvoy
/// creates. macOS adds and removes helper windows of its own classes, such as
/// `SPRoundedWindow` on macOS 27. A window with an observer has a subclass
/// named `NSKVONotifying_NSWindow`.
fn windows() -> usize {
    autoreleasepool(|_| {
        sys::app()
            .windows()
            .iter()
            .filter(|w| {
                let object: &AnyObject = w.as_ref();
                let name = object.class().name().to_bytes();
                name.strip_prefix(b"NSKVONotifying_").unwrap_or(name) == b"NSWindow"
            })
            .count()
    })
}

/// A closed dialog's window and tables, held weakly.
struct Closed {
    window: Weak<NSWindow>,
    tables: Vec<Weak<NSTableView>>,
}

impl Closed {
    fn alive(&self) -> usize {
        autoreleasepool(|_| {
            usize::from(self.window.load().is_some())
                + self.tables.iter().filter(|t| t.load().is_some()).count()
        })
    }
}

/// Opens a dialog with `open`, closes it, and returns its window and
/// tables, weakly.
fn open_close(f: &Fixture, name: &str, open: &dyn Fn(&Fixture)) -> Closed {
    autoreleasepool(|_| {
        open(f);
        let s = sheet(&f.app.frame.window).unwrap_or_else(|| panic!("{name} opens"));
        let closed = Closed {
            window: Weak::from_retained(&s),
            tables: find::<NSTableView>(&s)
                .iter()
                .map(Weak::from_retained)
                .collect(),
        };
        drop(s);
        end_sheets(&f.app.frame.window);
        closed
    })
}

/// Each dialog, opened from its menu command or the function the command
/// runs, then closed, leaves nothing behind: the sheet's window and tables
/// are freed, the count of QConvoy's windows is back where it started, and
/// so is the count of live controls in the zoom lists, which a measuring
/// label or a closed dialog's control would raise.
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
        let entries = widgets::zoom_entries();
        let closed: Vec<Closed> = (0..OPENS).map(|_| open_close(&f, name, &**open)).collect();
        let alive = || closed.iter().map(Closed::alive).sum::<usize>();
        let freed = pump_until(Duration::from_secs(30), || {
            alive() == 0 && windows() == start && widgets::zoom_entries() == entries
        });
        assert!(
            freed,
            "{name}: {} closed windows and tables alive, {} windows ({start} at the start), \
             {} zoomed controls ({entries} at the start)",
            alive(),
            windows(),
            widgets::zoom_entries()
        );
    }
}
