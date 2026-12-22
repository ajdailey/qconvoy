//! Every user-visible string of both programs, English only. Frontends and
//! controllers take their text from here, never from literals in view code.

use crate::enablement::Reason;
use crate::keymap::{CommandId, Menu, Program};
use crate::profiles::ProfileError;
use crate::send::table::RowState;

mod connection;
mod controls;
mod help;
mod window;

pub use connection::*;
pub use controls::{part, receive_control, send_control};
pub use help::*;
pub use window::*;

/// Fixed strings.
#[allow(missing_docs, reason = "each variant is its text")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Text {
    SendTitle,
    ReceiveTitle,
    Ready,
    Canceled,
    SaveProfileAsTitle,
    RenameProfileTitle,
    DeleteProfileTitle,
    ProfileNamePrompt,
    SwitchProfileTitle,
    KeyTextInvalid,
    TextRowSource,
    Stopped,
    Starting,
    Stopping,
}

/// A fixed string.
pub fn text(t: Text) -> &'static str {
    match t {
        Text::SendTitle => "QConvoy Send",
        Text::ReceiveTitle => "QConvoy Receive",
        Text::Ready => "Ready",
        Text::Canceled => "Canceled",
        Text::SaveProfileAsTitle => "Save Profile As",
        Text::RenameProfileTitle => "Rename Profile",
        Text::DeleteProfileTitle => "Delete Profile",
        Text::ProfileNamePrompt => "Profile name",
        Text::SwitchProfileTitle => "Switch Profile",
        Text::KeyTextInvalid => {
            "The text is not a QConvoy key; paste the key text from the receiver"
        }
        Text::TextRowSource => "Text tab",
        Text::Stopped => "Stopped",
        Text::Starting => "Starting the receiver",
        Text::Stopping => "Stopping the receiver",
    }
}

/// The display name of `program`: `QConvoy Send`.
pub fn title(program: Program) -> &'static str {
    match program {
        Program::Send => text(Text::SendTitle),
        Program::Receive => text(Text::ReceiveTitle),
    }
}

/// A menu-bar menu or cascade label, with its mnemonic.
pub fn menu(m: Menu) -> &'static str {
    match m {
        Menu::File => "&File",
        Menu::Edit => "&Edit",
        Menu::View => "&View",
        Menu::Theme => "&Theme",
        Menu::Help => "&Help",
    }
}

/// A command's menu label, with its mnemonic.
pub fn command(id: CommandId) -> &'static str {
    use CommandId as C;
    match id {
        C::AddFiles => "&Add Files...",
        C::AddFolder => "Add Fol&der...",
        C::QueueText => "Queue &Text",
        C::Send => "&Send",
        C::TestConnection => "Test &Connection",
        C::Cancel => "Ca&ncel",
        C::ShowKey => "Show &Key...",
        C::EnterKey => "Enter Ke&y...",
        C::Receive => "&Receive",
        C::Stop => "S&top",
        C::GenerateKey => "Ge&nerate Key...",
        C::ExportKey => "Export &Key...",
        C::ReceiveAtStartup => "Receive at &Startup",
        C::SaveProfile => "Save &Profile",
        C::SaveProfileAs => "Sa&ve Profile As...",
        C::RenameProfile => "Rena&me Profile...",
        C::DeleteProfile => "De&lete Profile...",
        C::ManageProfiles => "Mana&ge Profiles...",
        C::ImportProfile => "&Import Profile...",
        C::ExportProfile => "E&xport Profile...",
        C::ExportCliConfig => "Exp&ort CLI Configuration...",
        C::Quit => "&Quit",
        C::Cut => "Cu&t",
        C::Copy => "&Copy",
        C::Paste => "&Paste",
        C::SelectAll => "Select &All",
        C::RemoveSelected => "&Remove Selected",
        C::DeleteRows => "De&lete",
        C::MoveUp => "Move &Up",
        C::MoveDown => "Move Do&wn",
        C::MoveToTop => "Move to T&op",
        C::MoveToBottom => "Move to &Bottom",
        C::CopyDetails => "Copy D&etails",
        C::ShowInFolder => "Show &in Folder",
        C::CopyPath => "C&opy Path",
        C::RemoveFromLog => "Re&move from Log",
        C::ThemeLight => "&Light",
        C::ThemeDark => "&Dark",
        C::ThemeSystem => "&System",
        C::ZoomIn => "Zoom &In",
        C::ZoomOut => "Zoom &Out",
        C::ZoomReset => "&Reset Zoom",
        C::CommandPalette => "Command &Palette",
        C::UserGuide => "&User Guide",
        C::KeyboardShortcuts => "&Keyboard Shortcuts",
        C::CommandLineOptions => "&Command-Line Options",
        C::ShowLog => "Show L&og",
        C::DebugLogFile => "&Debug Log File",
        C::OpenLogFolder => "Open Log &Folder",
        C::OpenSettingsFolder => "Open &Settings Folder",
        C::ReportIssue => "&Report an Issue",
        C::CheckForUpdates => "Check for U&pdates...",
        C::About => "&About",
    }
}

/// The tooltip of a control disabled for `r`.
pub fn reason(r: Reason) -> &'static str {
    match r {
        Reason::Busy => "Wait for the current operation, or press Cancel",
        Reason::Sending => "Not while sending",
        Reason::Receiving => "Not while receiving; press Stop first",
        Reason::Starting => "The receiver is starting",
        Reason::Stopping => "The receiver is stopping",
        Reason::NotReceiving => "The receiver is not running",
        Reason::NoHost => "Enter the receiver host",
        Reason::NoPort => "Enter a port from 1 to 65535",
        Reason::NoAddress => "Enter an IP address to listen on",
        Reason::AllowInvalid => "Correct the Allow from list",
        Reason::NoLanding => "Choose a landing folder",
        Reason::NoKey => "Add a key to send",
        Reason::NoKeyFile => "Choose a key file",
        Reason::KeyNotLoaded => "The key file did not load; choose a valid key file",
        Reason::NothingToSend => "Add files to send; only Queued and Canceled rows are sent",
        Reason::NothingToCancel => "Nothing is running",
        Reason::NoSelection => "Select a row",
        Reason::AllInTransfer => "The selected rows are sending; use Delete to cancel them",
        Reason::AtTop => "Already at the top",
        Reason::AtBottom => "Already at the bottom",
        Reason::NotOneRow => "Select one row",
        Reason::TextRow => "A Text tab row has no folder",
        Reason::NoText => "Type or paste text first",
        Reason::TextTooLong => "Text is limited to 1 MiB",
        Reason::NoProfile => "Choose a profile first",
        Reason::ProfilesFull => "The profile list is full",
        Reason::Checking => "A check for updates is running",
    }
}

/// A refused profile operation.
pub fn profile_error(e: ProfileError) -> &'static str {
    match e {
        ProfileError::Full => "The profile list is full",
        ProfileError::NameEmpty => "A profile needs a name",
        ProfileError::NameInvalid => {
            "A profile name must be at most 100 characters, with no control or invisible formatting characters"
        }
        ProfileError::NameTaken => "Another profile has that name",
        ProfileError::Unknown => "That profile no longer exists",
    }
}

/// The Status column of a row.
pub fn row_state(s: &RowState) -> &'static str {
    match s {
        RowState::Queued => "Queued",
        RowState::Connecting => "Connecting",
        RowState::Sending { .. } => "Sending",
        RowState::AwaitingAck => "Awaiting acknowledgement",
        RowState::Landed { .. } => "Landed",
        RowState::Failed(_) => "Failed",
        RowState::Canceled => "Canceled",
        RowState::Unknown(_) => "Outcome unknown",
    }
}

/// Row counts for the status line.
#[allow(missing_docs, reason = "each field counts rows in that state")]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub total: usize,
    pub queued: usize,
    pub sending: usize,
    pub landed: usize,
    pub failed: usize,
    pub canceled: usize,
    pub unknown: usize,
}

/// The status line while a batch runs.
pub fn batch_running(c: &Counts) -> String {
    format!(
        "Sending {} of {} - {} landed, {} failed",
        c.sending, c.total, c.landed, c.failed
    )
}

/// The status line while a delivery waits to retry after its connection
/// failed: `why` is the row note, the error and the wait.
pub fn send_retry_wait(why: &str) -> String {
    format!("Connection failed: {why}")
}

/// The status line while a delivery waits to retry after reading its source
/// failed: `name` is the row's escaped name, `why` the row note.
pub fn source_retry_wait(name: &str, why: &str) -> String {
    format!("{name}: {why}")
}

/// The status line when a batch ends.
pub fn batch_done(c: &Counts) -> String {
    format!(
        "Done - {} landed, {} failed, {} canceled, {} outcome unknown",
        c.landed, c.failed, c.canceled, c.unknown
    )
}

/// A row's announcement when it reaches a final state.
pub fn row_announcement(name: &str, state: &str) -> String {
    format!("{name}: {state}")
}

/// The Details panel and Copy Details text of a row.
pub fn row_details(
    name: &str,
    source: &str,
    size: u64,
    state: &RowState,
    note: Option<&str>,
) -> String {
    let mut out = format!(
        "{name}\n{source}\n{}\n{}",
        size_text(size),
        row_state(state)
    );
    match state {
        RowState::Landed { name, earlier } => {
            out.push_str(&format!(
                " as {name}{}",
                if *earlier { " (earlier)" } else { "" }
            ));
        }
        RowState::Failed(why) | RowState::Unknown(why) => out.push_str(&format!(": {why}")),
        RowState::Sending { done } => out.push_str(&format!(" {}", size_text(*done))),
        _ => {}
    }
    if let Some(note) = note {
        out.push_str(&format!("\n{note}"));
    }
    out
}

/// Copy Details text: a row's details, then the recent log lines naming its
/// file.
pub fn copied_details(details: &str, lines: &[&str]) -> String {
    if lines.is_empty() {
        return details.to_string();
    }
    format!("{details}\n\nRecent log lines:\n{}", lines.join("\n"))
}

/// A size as `2.4 MB`, decimal units.
pub fn size_text(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["KB", "MB", "GB", "TB", "PB"];
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1000.0;
    let mut unit = 0usize;
    while value >= 1000.0 && unit < UNITS.len().saturating_sub(1) {
        value /= 1000.0;
        unit = unit.saturating_add(1);
    }
    format!("{value:.1} {}", UNITS.get(unit).unwrap_or(&"PB"))
}

/// `count` and `noun`, plural unless `count` is 1.
fn count_of(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("1 {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

/// Files added to the table.
pub fn added(count: usize) -> String {
    format!("Added {}", count_of(count, "file"))
}

/// Files added, with errors; `first` names the first error.
pub fn added_with_errors(count: usize, errors: usize, first: &str) -> String {
    format!(
        "Added {}; {errors} not added: {first}",
        count_of(count, "file")
    )
}

/// Rows removed from the table.
pub fn removed(count: usize) -> String {
    format!("Removed {}", count_of(count, "file"))
}

/// A single selected row moved.
pub fn moved_to(position: usize, total: usize) -> String {
    format!("Moved to {position} of {total}")
}

/// Test Connection in progress.
pub fn connecting(peer: &str) -> String {
    format!("Connecting to {peer}")
}

/// Test Connection succeeded.
pub fn connected(peer: &str) -> String {
    format!("Connected to {peer}; the key matches")
}

/// Test Connection failed.
pub fn connect_failed(why: &str) -> String {
    format!("Test Connection failed: {why}")
}

/// A profile was exported.
pub fn exported(path: &str) -> String {
    format!("Profile exported to {path}")
}

/// A profile was imported.
pub fn imported(name: &str) -> String {
    format!("Profile {name} imported")
}

/// An import of a profile already in the list.
pub fn already_present(name: &str) -> String {
    format!("Profile {name} is already in the list")
}

/// The Delete Profile question.
pub fn confirm_delete_profile(name: &str) -> String {
    format!("Delete the profile {name}?")
}

/// The question before a switch stops a receiver with transfers running.
pub fn confirm_switch(name: &str, transfers: usize) -> String {
    let verb = if transfers == 1 { "is" } else { "are" };
    format!(
        "{} {verb} in progress. Stop the receiver and switch to {name}?",
        count_of(transfers, "transfer")
    )
}

/// The receiver status line; `transfers` counts authenticated connections.
pub fn receiving(address: &str, transfers: usize) -> String {
    format!(
        "Receiving on {address} - {}",
        count_of(transfers, "connection")
    )
}

/// A Received log announcement.
pub fn received(name: &str) -> String {
    format!("Received {name}")
}

/// A key file was written.
pub fn key_written(path: &str) -> String {
    format!("Key written to {path}")
}

/// The offered name of a Text tab row: `text-YYYYMMDD-HHMMSS.txt` in UTC.
pub fn text_file_name(unix_ms: u64) -> String {
    let secs = unix_ms / 1000;
    let (days, day_secs) = (secs / 86_400, secs % 86_400);
    let (y, m, d) = civil(days);
    format!(
        "text-{y:04}{m:02}{d:02}-{:02}{:02}{:02}.txt",
        day_secs / 3600,
        day_secs % 3600 / 60,
        day_secs % 60
    )
}

/// Year, month and day of `days` since 1970-01-01 (proleptic Gregorian).
#[allow(
    clippy::arithmetic_side_effects,
    reason = "bounded: days is at most u64::MAX / 86_400 and every step stays in range"
)]
fn civil(days: u64) -> (u64, u64, u64) {
    let z = days.saturating_add(719_468);
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + u64::from(m <= 2);
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_of_one_are_singular() {
        assert_eq!(added(1), "Added 1 file");
        assert_eq!(added(2), "Added 2 files");
        assert!(added_with_errors(1, 1, "x").starts_with("Added 1 file; 1 not added"));
        assert!(confirm_switch("b", 1).starts_with("1 transfer is in progress."));
        assert!(confirm_switch("b", 3).starts_with("3 transfers are in progress."));
        assert_eq!(receiving("h:1", 1), "Receiving on h:1 - 1 connection");
        assert_eq!(receiving("h:1", 2), "Receiving on h:1 - 2 connections");
    }

    #[test]
    fn only_a_network_retry_says_connection_failed() {
        assert_eq!(send_retry_wait("w"), "Connection failed: w");
        assert_eq!(source_retry_wait("a.txt", "w"), "a.txt: w");
    }

    #[test]
    fn every_reason_has_text_and_sizes_read_well() {
        for r in Reason::ALL {
            assert!(!reason(r).is_empty());
        }
        assert_eq!(size_text(999), "999 B");
        assert_eq!(size_text(2_400_000), "2.4 MB");
        assert_eq!(size_text(6_100_000_000), "6.1 GB");
    }

    #[test]
    fn the_received_cap_groups_thousands() {
        assert_eq!(received_cap(10_000), "10,000 max");
        assert_eq!(received_cap(999), "999 max");
        assert_eq!(received_cap(1_234_567), "1,234,567 max");
    }

    #[test]
    fn progress_reads_as_a_whole_percent() {
        assert_eq!(progress_text(0, 0), "0%");
        assert_eq!(progress_text(1, 3), "33%");
        assert_eq!(progress_text(u64::MAX, u64::MAX), "100%");
        assert_eq!(progress_text(5, 4), "100%");
        assert_eq!(fraction_text(1.0 / 3.0), "33%");
        assert_eq!(fraction_text(1.0), "100%");
        assert_eq!(fraction_text(-1.0), "0%");
    }

    #[test]
    fn text_names_carry_the_utc_time() {
        assert_eq!(text_file_name(0), "text-19700101-000000.txt");
        // 2026-11-28 21:14:02 UTC.
        assert_eq!(
            text_file_name(1_795_900_442_000),
            "text-20261128-211402.txt"
        );
        assert_eq!(text_file_name(951_782_400_000), "text-20000229-000000.txt");
    }
}
