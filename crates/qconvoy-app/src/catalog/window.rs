//! Strings of the main windows, dialogs and Help windows that no command or
//! control label covers. Dialog buttons mark the mnemonic with `&`; window
//! buttons and tabs carry none, since their commands have keys.

use crate::view::FileKind;

/// The Files tab.
pub const TAB_FILES: &str = "Files";
/// The Text tab.
pub const TAB_TEXT: &str = "Text";
/// Send table column: name.
pub const COLUMN_NAME: &str = "Name";
/// Send table column: size.
pub const COLUMN_SIZE: &str = "Size";
/// Send table column: status.
pub const COLUMN_STATUS: &str = "Status";
/// Send table column: progress.
pub const COLUMN_PROGRESS: &str = "Progress";
/// The Browse button beside a path field.
pub const BROWSE: &str = "Browse...";
/// The hint under the Send table.
pub const DROP_HINT: &str = "Drop files and folders here";
/// The Details panel's Copy button.
pub const COPY: &str = "Copy";
/// The profile switcher while no profile is saved.
pub const NO_PROFILE: &str = "No saved profile";
/// The status-bar marker after a new warning.
pub const NEW_WARNING: &str = "New warning";
/// The marker's tooltip.
pub const NEW_WARNING_HINT: &str = "A warning was logged; select Help > Show Log to read it";

/// Dialog button: OK.
pub const OK: &str = "&OK";
/// Dialog button: Cancel.
pub const CANCEL: &str = "&Cancel";
/// Dialog button: Yes.
pub const YES: &str = "&Yes";
/// Dialog button: No.
pub const NO: &str = "&No";
/// Dialog button: Copy.
pub const DIALOG_COPY: &str = "&Copy";
/// The Show Key dialog's Copy button.
pub const COPY_KEY: &str = "&Copy Key";

/// The Enter Key dialog's title.
pub const ENTER_KEY_TITLE: &str = "Enter Key";
/// The Enter Key dialog's prompt.
pub const ENTER_KEY_PROMPT: &str = "Paste the key text from the receiver";
/// The key prompt of a profile without a key file.
pub const PROFILE_KEY_TITLE: &str = "Key for This Profile";
/// The Show Key dialog's title.
pub const SHOW_KEY_TITLE: &str = "Key Text";
/// The Show Key dialog's text.
pub const SHOW_KEY_TEXT: &str = "Anyone with this text can send to the receiver or act as it. Copy it only to the other computer.";

/// Help > Show Log: the window title.
pub const LOG_TITLE: &str = "Log";
/// Help > Keyboard Shortcuts: the window title.
pub const SHORTCUTS_TITLE: &str = "Keyboard Shortcuts";
/// Keyboard Shortcuts and the palette: the filter field.
pub const FILTER: &str = "Filter";
/// Keyboard Shortcuts column: command.
pub const COLUMN_COMMAND: &str = "Command";
/// Keyboard Shortcuts column: menu path.
pub const COLUMN_MENU: &str = "Menu";
/// Keyboard Shortcuts column: keys.
pub const COLUMN_KEYS: &str = "Keys";
/// View > Command Palette: the window title.
pub const PALETTE_TITLE: &str = "Command Palette";
/// The palette's field.
pub const PALETTE_PROMPT: &str = "Type letters of a command";

/// Received log column: landing time.
pub const COLUMN_TIME: &str = "Time (local)";
/// Received log column: the landed name.
pub const COLUMN_LANDED_AS: &str = "Landed as";
/// Received log column: the sender's address.
pub const COLUMN_FROM: &str = "From";
/// The widest usual cell of a table column, which sizes the column with
/// its title; the name column takes the rest. Never shown.
pub const SAMPLE_TIME: &str = "2026-12-31 23:59:59";
/// See [`SAMPLE_TIME`].
pub const SAMPLE_SIZE: &str = "999.9 MB";
/// See [`SAMPLE_TIME`].
pub const SAMPLE_FROM: &str = "255.255.255.255";
/// See [`SAMPLE_TIME`].
pub const SAMPLE_STATUS: &str = "Awaiting acknowledgement";
/// See [`SAMPLE_TIME`]: the progress bar's width.
pub const SAMPLE_PROGRESS: &str = "0000000000000";
/// The widest key fingerprint, which sizes the least width of its field.
/// Never shown.
pub const SAMPLE_FINGERPRINT: &str = "DDDD-DDDD-DDDD-DDDD";

/// Between an address field and its port field, in place of a "Port"
/// label; the port field keeps the name "Port".
pub const PORT_SEPARATOR: &str = ":";

/// The accessible name of a table's column header row.
pub fn column_headers(table: &str) -> String {
    format!("{table} column headers")
}

/// The heading over the Received log.
pub const RECEIVED_HEADING: &str = "Received";
/// The note beside the Received log's buttons.
pub const NO_OPEN_HINT: &str = "Received files are not opened from here";

/// A Send row's progress column: `done` of `total` bytes as a whole
/// percent, `0%` for an empty file.
pub fn progress_text(done: u64, total: u64) -> String {
    let percent = u128::from(done.min(total))
        .saturating_mul(100)
        .checked_div(u128::from(total))
        .unwrap_or(0);
    format!("{percent}%")
}

/// A progress fraction from 0 to 1 as a whole percent, as
/// [`progress_text`] writes it.
pub fn fraction_text(fraction: f64) -> String {
    format!("{:.0}%", (fraction.clamp(0.0, 1.0) * 100.0).floor())
}

/// A Send table row's accessible name: file, state and, while sending,
/// progress.
pub fn row_name(name: &str, status: &str, progress: Option<&str>) -> String {
    match progress {
        Some(p) => format!("{name}, {status}, {p}"),
        None => format!("{name}, {status}"),
    }
}

/// The Received log's row cap, beside its heading.
pub fn received_cap(rows: usize) -> String {
    let text = rows.to_string();
    let mut out = String::new();
    for (i, c) in text.chars().enumerate() {
        if i > 0 && text.len().checked_sub(i).is_some_and(|r| r % 3 == 0) {
            out.push(',');
        }
        out.push(c);
    }
    format!("{out} max")
}

/// The Allow from field while it is empty.
pub const ALLOW_ANY: &str = "Any address";

/// The error beside the Allow from field for an entry that does not parse.
pub fn allow_error(e: &qconvoy_core::allow::AllowError) -> String {
    use qconvoy_core::allow::{MAX_ENTRIES, Problem};
    match e.problem {
        Problem::NotAnAddress => format!("Not an IP address or prefix: {}", e.entry),
        Problem::PrefixTooLong(max) => format!("Prefix length over {max}: {}", e.entry),
        Problem::HostBits(net) => format!("Use {net} instead of {}", e.entry),
        Problem::CoversIpv4 => format!("Prefix covers every IPv4 address: {}", e.entry),
        Problem::TooMany => format!("More than {MAX_ENTRIES} entries"),
    }
}

/// The staging field while it is the default beside the landing folder.
pub fn staging_default(path: &str) -> String {
    format!("Default: {path}")
}
/// The staging field's clear icon.
pub const STAGING_RESET_HINT: &str =
    "Use the default staging folder (or press Delete or Backspace in the field)";
/// The staging field's clear icon while the default is in use.
pub const STAGING_RESET_DEFAULT: &str = "The default staging folder is in use";

/// Manage Profiles: the window title.
pub const MANAGE_TITLE: &str = "Manage Profiles";
/// Manage Profiles: Rename.
pub const MANAGE_RENAME: &str = "&Rename...";
/// Manage Profiles: Delete.
pub const MANAGE_DELETE: &str = "&Delete...";
/// Manage Profiles: Export.
pub const MANAGE_EXPORT: &str = "&Export...";
/// Manage Profiles: Import.
pub const MANAGE_IMPORT: &str = "&Import...";

/// The macOS application menu's Preferences item.
pub const PREFERENCES_MENU: &str = "Preferences...";
/// The macOS Preferences sheet's title.
pub const PREFERENCES_TITLE: &str = "Preferences";
/// The macOS application menu's Hide Others item.
pub const HIDE_OTHERS: &str = "Hide Others";
/// The macOS application menu's Show All item.
pub const SHOW_ALL: &str = "Show All";
/// The macOS busy indicator's accessible name.
pub const BUSY: &str = "Working";

/// The macOS application menu's About item for `program`, a display name.
pub fn about_app(program: &str) -> String {
    format!("About {program}")
}

/// The macOS application menu's Hide item for `program`, a display name.
pub fn hide_app(program: &str) -> String {
    format!("Hide {program}")
}

/// The macOS application menu's Quit item for `program`, a display name.
pub fn quit_app(program: &str) -> String {
    format!("Quit {program}")
}

/// Help > Command-Line Options: the text for `program`.
pub fn command_line_help(program: &str) -> String {
    format!(
        "usage: {program} [--settings <dir>]\n\n\
         --settings <dir>\n    Keep the settings, profiles and logs in <dir>.\n\n\
         Without --settings, the settings folder is the program's own folder if it \
         contains portable.txt or qconvoy.toml, otherwise the per-user folder. About \
         shows the folder in use."
    )
}

/// Help > User Guide when the guide is not installed.
pub fn guide_missing(path: &str) -> String {
    format!("The user guide is not installed: {path}")
}

/// A browser, file manager or folder that did not open.
pub fn open_failed(what: &str, why: &str) -> String {
    format!("Could not open {what}: {why}")
}

/// A file chooser's title for `kind`, opening or saving.
pub fn chooser_title(kind: FileKind, save: bool) -> &'static str {
    match (kind, save) {
        (FileKind::Key, false) => "Choose Key File",
        (FileKind::Key, true) => "Save Key File",
        (FileKind::Profile, false) => "Import Profile",
        (FileKind::Profile, true) => "Export Profile",
        (FileKind::Send, _) => "Add Files",
        (FileKind::SendFolder, _) => "Add Folder",
        (FileKind::Directory, _) => "Choose Folder",
        (FileKind::CliConfig, _) => "Export CLI Configuration",
    }
}

/// The name a save chooser offers for `kind`.
pub fn chooser_types(kind: FileKind) -> &'static [(&'static str, &'static str)] {
    const ALL: (&str, &str) = ("All files", "*.*");
    match kind {
        FileKind::Key => &[("Key files (*.key)", "*.key"), ALL],
        FileKind::Profile | FileKind::CliConfig => &[("TOML files (*.toml)", "*.toml"), ALL],
        FileKind::Send => &[ALL],
        FileKind::SendFolder | FileKind::Directory => &[],
    }
}

/// The file name a Save chooser proposes for `kind`.
pub fn chooser_name(kind: FileKind) -> Option<&'static str> {
    match kind {
        FileKind::Key => Some("qconvoy.key"),
        FileKind::Profile => Some("profile.toml"),
        FileKind::CliConfig => Some("qconvoy.toml"),
        FileKind::Send | FileKind::SendFolder | FileKind::Directory => None,
    }
}
