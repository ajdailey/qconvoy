//! Accessible names and tooltips of every control, as `(name, hint)`. The
//! name is also the visible label of a field; the hint is the tooltip of an
//! enabled control, before its keys.

use crate::labels::Part;
use crate::receive::ReceiveControl;
use crate::send::SendControl;

/// A Send control's name and hint.
pub fn send_control(c: SendControl) -> (&'static str, &'static str) {
    use SendControl as S;
    match c {
        S::HostField => ("Receiver host", "Host name or IP address of the receiver"),
        S::PortField => ("Port", "Receiver port, 1 to 65535"),
        S::SessionsField => ("Sessions", "Files sent at once, 1 to 4"),
        S::KeyField => ("Key file", "The key file shared with the receiver"),
        S::BrowseKey => ("Browse for key file", "Choose the key file"),
        S::ShowKey => ("Show key", "Show the key text to copy to the receiver"),
        S::EnterKey => ("Enter key", "Paste key text and save it as a key file"),
        S::ProfileSwitcher => ("Profile", "Switch to a saved profile"),
        S::AddFiles => ("Add files", "Add files to send"),
        S::AddFolder => ("Add folder", "Add every file in a folder"),
        S::QueueText => ("Queue text", "Send the Text tab as a file"),
        S::RemoveSelected => (
            "Remove selected",
            "Remove the selected rows that are not sending",
        ),
        S::DeleteRows => (
            "Delete",
            "Remove the selected rows and cancel their transfers",
        ),
        S::MoveUp => ("Move up", "Send the selected rows earlier"),
        S::MoveDown => ("Move down", "Send the selected rows later"),
        S::MoveToTop => ("Move to top", "Send the selected rows first"),
        S::MoveToBottom => ("Move to bottom", "Send the selected rows last"),
        S::CopyDetails => ("Copy details", "Copy the selected row's details"),
        S::ShowInFolder => ("Show in folder", "Show the selected file in its folder"),
        S::TestConnection => ("Test connection", "Connect and check that the key matches"),
        S::Send => ("Send", "Send the queued files"),
        S::Cancel => ("Cancel", "Stop the running operation"),
    }
}

/// A Receive control's name and hint.
pub fn receive_control(c: ReceiveControl) -> (&'static str, &'static str) {
    use ReceiveControl as R;
    match c {
        R::BindField => (
            "Listen address",
            "IP address to listen on; 0.0.0.0 for every interface",
        ),
        R::PortField => ("Port", "Port to listen on, 1 to 65535"),
        R::AllowField => (
            "Allow from",
            "Sender addresses and prefixes allowed to connect, separated by commas, such as 192.0.2.0/24; empty for any address",
        ),
        R::LandingField => ("Landing folder", "Folder received files land in"),
        R::BrowseLanding => ("Browse for landing folder", "Choose the landing folder"),
        R::StagingField => (
            "Staging folder",
            "Folder for partial files; leave empty to use one beside the landing folder",
        ),
        R::BrowseStaging => ("Browse for staging folder", "Choose the staging folder"),
        R::KeyField => ("Key file", "The key file shared with the sender"),
        R::BrowseKey => ("Browse for key file", "Choose the key file"),
        R::GenerateKey => ("Generate key", "Write a new key file"),
        R::ExportKey => ("Export key", "Write a copy of the key file for the sender"),
        R::ReceiveAtStartup => (
            "Receive at startup",
            "Start receiving when the program starts",
        ),
        R::ProfileSwitcher => ("Profile", "Switch to a saved profile"),
        R::Receive => ("Receive", "Start receiving"),
        R::Stop => ("Stop", "Stop receiving after the file being saved"),
        R::ShowInFolder => ("Show in folder", "Show the selected file in its folder"),
        R::CopyPath => ("Copy path", "Copy the selected file's path"),
        R::RemoveFromLog => (
            "Remove from log",
            "Remove the selected rows; the files stay",
        ),
    }
}

/// A window part's name and hint.
pub fn part(p: Part) -> (&'static str, &'static str) {
    match p {
        Part::SendTable => ("Files to send", "Files in send order"),
        Part::SendTabs => (
            "What to send",
            "The Files and Text tabs; the Left and Right arrow keys switch tabs",
        ),
        Part::TextField => ("Text to send", "Text sent as one file, up to 1 MiB"),
        Part::Details => ("Details", "The selected row"),
        Part::ReceivedLog => ("Received files", "Files landed since the receiver started"),
        Part::Status => ("Status", "What the program is doing"),
        Part::Fingerprint => (
            "Key fingerprint",
            "Fingerprint of the key in use; compare it with the other side",
        ),
        Part::KeyText => ("Key text", "Key text; it is never shown or read aloud"),
    }
}
