//! The program settings file: theme, window size, log and update options,
//! and the last-used connection fields.
//!
//! Each program keeps its own file in the settings directory
//! (`qconvoy_core::settings`). A file over 1 MiB, not UTF-8, unparsable or of
//! an unknown version is kept as `<name>.invalid` and the defaults load with
//! one warning. Zoom is not stored.

use std::path::{Path, PathBuf};

use qconvoy_core::config::{load_file, save_file, set_aside};
use qconvoy_core::settings::Settings;
use serde::{Deserialize, Serialize};

use crate::keymap::Program;

/// The file version this build reads and writes.
pub const VERSION: u32 = 1;
/// Smallest stored window side, in logical pixels.
pub const MIN_SIDE: u32 = 200;
/// Largest stored window side, in logical pixels.
pub const MAX_SIDE: u32 = 16_384;

/// View > Theme.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// Light palette.
    Light,
    /// Dark palette.
    Dark,
    /// Follows the operating system while running.
    #[default]
    System,
}

/// The release channel of the update check.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    /// Final releases.
    #[default]
    Stable,
    /// Release candidates too.
    Testing,
}

/// The main window size in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub struct WindowSize {
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
}

impl WindowSize {
    /// The size with each side clamped to [`MIN_SIDE`]..=[`MAX_SIDE`].
    pub fn clamped(self) -> WindowSize {
        WindowSize {
            width: self.width.clamp(MIN_SIDE, MAX_SIDE),
            height: self.height.clamp(MIN_SIDE, MAX_SIDE),
        }
    }
}

/// The settings file of one program. Fields the program does not use are
/// kept as read.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct Prefs {
    /// File version; a missing version reads as 1.
    pub version: u32,
    /// View > Theme.
    pub theme: Theme,
    /// Main window size; `None` until the window is first closed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<WindowSize>,
    /// Help > Debug Log File.
    pub debug_log_file: bool,
    /// "Check for updates at startup".
    pub check_updates_at_startup: bool,
    /// Update channel.
    pub update_channel: Channel,
    /// Receive at Startup (Receive only).
    pub receive_at_startup: bool,
    /// The last-used connection fields, read by `crate::last`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last: Option<toml::Table>,
}

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs {
            version: VERSION,
            theme: Theme::System,
            window: None,
            debug_log_file: false,
            check_updates_at_startup: false,
            update_channel: Channel::Stable,
            receive_at_startup: false,
            last: None,
        }
    }
}

/// The settings file of `program` in `settings`.
pub fn path(settings: &Settings, program: Program) -> PathBuf {
    settings.dir.join(match program {
        Program::Send => "qconvoy-send.toml",
        Program::Receive => "qconvoy-receive.toml",
    })
}

/// Reads `path`; the warning, when set, is logged once by the caller.
pub fn load(path: &Path) -> (Prefs, Option<String>) {
    let (mut prefs, warning): (Prefs, _) = load_file(path);
    if warning.is_none() && prefs.version != VERSION {
        let why = format!("version {} is not {VERSION}", prefs.version);
        return (Prefs::default(), Some(set_aside(path, &why)));
    }
    prefs.window = prefs.window.map(WindowSize::clamped);
    (prefs, warning)
}

/// Writes `prefs` to `path` atomically.
pub fn save(path: &Path, prefs: &Prefs) -> std::io::Result<()> {
    save_file(path, prefs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::TempDir;

    #[test]
    fn values_round_trip_and_sizes_are_clamped() {
        let dir = TempDir::new("prefs");
        let p = dir.path().join("p.toml");
        let prefs = Prefs {
            theme: Theme::Dark,
            window: Some(WindowSize {
                width: 900,
                height: 600,
            }),
            receive_at_startup: true,
            ..Prefs::default()
        };
        save(&p, &prefs).unwrap();
        assert_eq!(load(&p), (prefs, None));
        std::fs::write(&p, "[window]\nwidth = 1\nheight = 99999\n").unwrap();
        let (read, warning) = load(&p);
        assert_eq!(warning, None);
        assert_eq!(
            read.window,
            Some(WindowSize {
                width: MIN_SIDE,
                height: MAX_SIDE
            })
        );
    }

    #[test]
    fn a_malformed_large_or_newer_file_is_kept_aside() {
        let dir = TempDir::new("prefs");
        let p = dir.path().join("p.toml");
        let invalid = dir.path().join("p.toml.invalid");
        for body in [
            b"theme = ".to_vec(),
            vec![b'#'; 1024 * 1024 + 1],
            b"version = 2\n".to_vec(),
            b"\xff".to_vec(),
        ] {
            std::fs::write(&p, &body).unwrap();
            let (read, warning) = load(&p);
            assert_eq!(read, Prefs::default());
            assert!(warning.unwrap().contains("p.toml.invalid"));
            assert!(!p.exists());
            assert_eq!(std::fs::read(&invalid).unwrap(), body);
        }
        assert_eq!(load(&p), (Prefs::default(), None));
    }

    #[test]
    fn deep_nesting_is_refused_without_overflow() {
        let dir = TempDir::new("prefs");
        let p = dir.path().join("p.toml");
        let mut body = "theme = ".to_string();
        body.push_str(&"[".repeat(500_000));
        std::fs::write(&p, &body).unwrap();
        let (read, warning) = load(&p);
        assert_eq!(read, Prefs::default());
        assert!(warning.is_some());
    }
}
