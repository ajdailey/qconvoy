//! Strings of the About dialog, the update check, the command palette and
//! Export CLI Configuration.

use qconvoy_core::settings::Mode;

use crate::keymap::Menu;
use crate::prefs::Channel;
use crate::update::Manager;

/// About: the one-line description.
pub const ABOUT_DESCRIPTION: &str = "Moves files between two hosts, each delivered exactly once.";
/// About: the copyright line.
pub const ABOUT_COPYRIGHT: &str = "Copyright 2026 Adam Dailey";
/// About: the license sentence.
pub const ABOUT_LICENSE: &str = "Licensed under the Apache License, Version 2.0";
/// About: the Licenses button and window title.
pub const LICENSES: &str = "&Licenses";
/// About: the Copy Details button.
pub const COPY_DETAILS: &str = "&Copy Details";
/// About and the update dialog: the Close button.
pub const CLOSE: &str = "Close";

/// About: the version line.
pub fn about_version(version: &str) -> String {
    format!("QConvoy {version}")
}

/// About: the operating system line.
pub fn about_os(os: &str) -> String {
    format!("OS: {os}")
}

/// About: the toolkit line.
pub fn about_toolkit(toolkit: &str) -> String {
    format!("Toolkit: {toolkit}")
}

/// About: the settings line, with how the directory was chosen.
pub fn about_settings(dir: &str, mode: Mode) -> String {
    let how = match mode {
        Mode::Explicit => "--settings",
        Mode::Portable => "portable",
        Mode::PerUser => "per-user",
    };
    format!("Settings: {dir} ({how})")
}

/// Licenses: the heading over one file.
pub fn licenses_heading(name: &str) -> String {
    format!("==== {name} ====")
}

/// The update dialog's title.
pub const UPDATE_TITLE: &str = "Check for Updates";
/// The update dialog's button that opens the release page.
pub const OPEN_RELEASE_PAGE: &str = "&Open Release Page";
/// The update dialog's startup option.
pub const CHECK_AT_STARTUP: &str = "Check for updates at &startup";
/// The update dialog's channel label.
pub const UPDATE_CHANNEL: &str = "Release &channel";

/// A channel's name.
pub fn channel(c: Channel) -> &'static str {
    match c {
        Channel::Stable => "Stable (final releases)",
        Channel::Testing => "Testing (release candidates too)",
    }
}

/// A newer release was found.
pub fn update_available(version: &str) -> String {
    format!("QConvoy {version} is available.")
}

/// A package-managed install is told how to update.
pub fn update_with(manager: Manager) -> String {
    let name = match manager {
        Manager::Apt => "apt",
        Manager::Yum => "yum or dnf",
    };
    format!("This copy was installed by {name}; update it with {name}.")
}

/// This build is the newest.
pub fn up_to_date(version: &str) -> String {
    format!("QConvoy {version} is the newest version.")
}

/// The check failed.
pub fn update_failed(why: &str) -> String {
    format!("The update check failed: {why}")
}

/// The update server could not be reached; `cause` is the network error.
pub fn update_unreachable(cause: &str) -> String {
    format!("could not reach the update server ({cause})")
}

/// The secure connection to the update server failed; `cause` is the TLS error.
pub fn update_insecure(cause: &str) -> String {
    format!("could not make a secure connection to the update server ({cause})")
}

/// The update server answered with an HTTP error status.
pub fn update_status(status: u16) -> String {
    format!("the update server returned an error (HTTP status {status})")
}

/// The palette's group of a command: its menu path.
pub fn menu_path(menu: Menu) -> String {
    let name = |m| crate::keymap::display(super::menu(m));
    match menu {
        Menu::Theme => format!("{} > {}", name(Menu::View), name(Menu::Theme)),
        other => name(other),
    }
}

/// The palette's group of the profile entries.
pub const PALETTE_PROFILES: &str = "Profile";

/// A Send palette entry that switches to a profile.
pub fn palette_connect(name: &str) -> String {
    format!("Connect: {name}")
}

/// A Receive palette entry that switches to a profile.
pub fn palette_receive(name: &str) -> String {
    format!("Receive: {name}")
}

/// Export CLI Configuration wrote its file.
pub fn cli_exported(path: &str) -> String {
    format!("CLI configuration written to {path}")
}
