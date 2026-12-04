//! The About dialog's content, toolkit-free. The frontend supplies the
//! facts only its toolkit knows ([`Runtime`]) and lays the model out.

use std::path::PathBuf;

use qconvoy_core::escape;
use qconvoy_core::settings::{Mode, Settings};

use crate::catalog::{self, Text};
use crate::keymap::Program;

/// The project page; the About link opens it and nothing else.
pub const PROJECT_URL: &str = "https://github.com/ajdailey/qconvoy";
/// The issue page Help > Report an Issue opens.
pub const ISSUES_URL: &str = "https://github.com/ajdailey/qconvoy/issues";

const LICENSE: &str = include_str!("../../../LICENSE");
const NOTICE: &str = include_str!("../../../NOTICE");
const THIRD_PARTY: &str = include_str!("../../../THIRD-PARTY.txt");

/// Facts the frontend reads from its toolkit and the operating system.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Runtime {
    /// The operating system's version, `24.04` or `10.0.26100`.
    pub os_version: String,
    /// The toolkit and its version: `Win32`, `GTK 4.14.2`, `AppKit (macOS 15.1)`.
    pub toolkit: String,
}

/// What the About dialog shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct About {
    /// The program.
    pub program: Program,
    /// This build's version.
    pub version: String,
    /// Operating system name, version and architecture.
    pub os: String,
    /// Toolkit and version.
    pub toolkit: String,
    /// The settings directory.
    pub settings_dir: PathBuf,
    /// How it was chosen; portable on or off.
    pub mode: Mode,
}

impl About {
    /// The About content of `program`.
    pub fn new(program: Program, settings: &Settings, runtime: &Runtime) -> About {
        let os = match std::env::consts::OS {
            "linux" => "Linux",
            "windows" => "Windows",
            "macos" => "macOS",
            other => other,
        };
        About {
            program,
            version: build_version().to_string(),
            os: [os, runtime.os_version.as_str(), std::env::consts::ARCH]
                .iter()
                .filter(|s| !s.is_empty())
                .copied()
                .collect::<Vec<_>>()
                .join(" "),
            toolkit: runtime.toolkit.clone(),
            settings_dir: settings.dir.clone(),
            mode: settings.mode,
        }
    }

    /// The bold title: `QConvoy Send 0.1.0`.
    pub fn title(&self) -> String {
        let name = match self.program {
            Program::Send => catalog::text(Text::SendTitle),
            Program::Receive => catalog::text(Text::ReceiveTitle),
        };
        format!("{name} {}", self.version)
    }

    /// The fixed lines under the title: description, link, copyright and
    /// license.
    pub fn lines(&self) -> [&'static str; 4] {
        [
            catalog::ABOUT_DESCRIPTION,
            PROJECT_URL,
            catalog::ABOUT_COPYRIGHT,
            catalog::ABOUT_LICENSE,
        ]
    }

    /// The runtime facts, one per line; also the Copy Details text after
    /// the title.
    pub fn facts(&self) -> Vec<String> {
        vec![
            catalog::about_version(&self.version),
            catalog::about_os(&self.os),
            catalog::about_toolkit(&self.toolkit),
            catalog::about_settings(&escape::path(&self.settings_dir), self.mode),
        ]
    }

    /// Copy Details: the title and the facts. Holds no key material.
    pub fn details(&self) -> String {
        let mut lines = vec![self.title()];
        lines.extend(self.facts());
        lines.join("\n")
    }
}

/// This build's full version, as the packages name it (`0.1.0-rc1`,
/// `0.1.0+1a2b3c4`): `QCONVOY_BUILD_VERSION` at build time, which
/// `scripts/build.sh` sets from `scripts/version.sh`, else the crate version.
pub fn build_version() -> &'static str {
    option_env!("QCONVOY_BUILD_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
}

/// The Licenses text: `LICENSE`, `NOTICE` and `THIRD-PARTY.txt`, each under
/// a heading.
pub fn licenses() -> String {
    [
        ("LICENSE", LICENSE),
        ("NOTICE", NOTICE),
        ("THIRD-PARTY.txt", THIRD_PARTY),
    ]
    .iter()
    .map(|(name, text)| format!("{}\n\n{text}", catalog::licenses_heading(name)))
    .collect::<Vec<_>>()
    .join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{TempDir, settings};

    #[test]
    fn the_model_carries_title_facts_and_licenses() {
        let dir = TempDir::new("about");
        let s = settings(dir.path());
        let runtime = Runtime {
            os_version: "24.04".into(),
            toolkit: "GTK 4.14.2".into(),
        };
        let about = About::new(Program::Receive, &s, &runtime);
        assert!(about.title().starts_with("QConvoy Receive "));
        assert!(about.os.contains("24.04"));
        assert_eq!(about.lines()[1], PROJECT_URL);
        let details = about.details();
        assert!(details.contains("Toolkit: GTK 4.14.2"), "{details}");
        assert!(details.contains(&escape::path(&s.dir)), "{details}");
        assert!(!details.contains("qconvoy-key-v1"));
        let text = licenses();
        assert!(text.contains("Apache License") && text.contains("Copyright 2026 Adam Dailey"));
        let order = [
            "==== LICENSE ====",
            "==== NOTICE ====",
            "==== THIRD-PARTY.txt ====",
        ]
        .map(|h| text.find(h));
        assert!(order.iter().all(Option::is_some), "{order:?}");
        assert!(order.is_sorted(), "{order:?}");
        assert!(text.contains("Third-party software in QConvoy distributions"));
    }
}
