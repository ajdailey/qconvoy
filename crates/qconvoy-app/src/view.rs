//! View traits: what a frontend renders and the requests it carries out.
//!
//! A view renders state and forwards input to its controller; it decides no
//! enabled state and holds no domain state. Every method is called on the UI
//! thread. A dialog is opened by [`WindowView::ask`] and answered by the
//! controller's `answer` with the same [`AskId`]; an answer to an older ask
//! is dropped.

use std::path::PathBuf;

use zeroize::Zeroizing;

use crate::enablement::Enabled;
use crate::fields::{ReceiveFields, SendFields};
use crate::keymap::CommandId;
use crate::prefs::Theme;
use crate::receive::{ReceiveControl, ReceivedRow};
use crate::send::{RowView, SendControl};

/// Key text: zeroized on drop, and its `Debug` shows no text.
pub struct Secret(pub Zeroizing<String>);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(..)")
    }
}

impl std::ops::Deref for Secret {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

/// Names one open dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AskId(pub u64);

/// A file a chooser picks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    /// A key file.
    Key,
    /// A profile export file.
    Profile,
    /// Files to send.
    Send,
    /// A folder to send.
    SendFolder,
    /// The landing or staging directory.
    Directory,
}

/// A dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// A one-line text, `title` and `prompt` from the catalog.
    Text {
        /// Dialog title.
        title: &'static str,
        /// Field label.
        prompt: &'static str,
        /// Initial value.
        initial: String,
    },
    /// Yes or No.
    Confirm {
        /// Dialog title.
        title: &'static str,
        /// The question.
        text: String,
    },
    /// Key text in a masked field; answered with [`Answer::Secret`].
    KeyText,
    /// Choose files to open; answered with [`Answer::Paths`].
    OpenFiles(FileKind),
    /// Choose one file or folder to open.
    Open(FileKind),
    /// Choose a file to write; the chooser confirms replacing one.
    Save(FileKind),
}

/// A dialog's answer.
#[derive(Debug)]
pub enum Answer {
    /// Text entered.
    Text(String),
    /// Key text entered.
    Secret(Secret),
    /// Yes.
    Yes,
    /// One path chosen.
    Path(PathBuf),
    /// Paths chosen.
    Paths(Vec<PathBuf>),
    /// Canceled, No or closed.
    Canceled,
}

/// Work the view carries out for the controller.
#[derive(Debug)]
pub enum Request {
    /// Put text on the clipboard.
    CopyText(String),
    /// Show the file in the system file manager, selected.
    ShowInFolder(PathBuf),
    /// Open a folder in the system file manager.
    OpenFolder(PathBuf),
    /// Open the Manage Profiles dialog over the switcher's list; its buttons
    /// call the controller's `manage_profile`.
    ManageProfiles,
    /// Show key text in the Show Key dialog.
    ShowKeyText(Secret),
    /// Announce a change to a screen reader, politely.
    Announce(String),
    /// Close the main window; the frontend then calls the controller's
    /// `close`.
    CloseWindow,
}

/// What both programs render.
pub trait WindowView {
    /// The busy cursor over the window while true.
    fn set_busy(&mut self, busy: bool);
    /// The status line.
    fn set_status(&mut self, text: &str);
    /// The theme, applied at once.
    fn set_theme(&mut self, theme: Theme);
    /// The zoom in percent.
    fn set_zoom(&mut self, percent: u16);
    /// The profile switcher: names in order and the selected one.
    fn set_profiles(&mut self, names: &[String], selected: Option<usize>);
    /// The fingerprint of the key in use, if any.
    fn set_fingerprint(&mut self, text: Option<&str>);
    /// Enabled state of every menu command, with check state for check and
    /// radio items.
    fn set_commands(&mut self, states: &[(CommandId, Enabled, Option<bool>)]);
    /// Opens a dialog.
    fn ask(&mut self, id: AskId, ask: Ask);
    /// Carries out a request.
    fn request(&mut self, request: Request);
}

/// The `qconvoy-send` main window.
pub trait SendView: WindowView {
    /// The connection fields.
    fn set_fields(&mut self, fields: &SendFields);
    /// Every table row, in send order.
    fn set_rows(&mut self, rows: &[RowView]);
    /// One changed row.
    fn set_row(&mut self, index: usize, row: &RowView);
    /// The selected rows.
    fn set_selection(&mut self, rows: &[usize]);
    /// The Details panel of the selected row.
    fn set_details(&mut self, text: &str);
    /// Enabled state of every control.
    fn set_controls(&mut self, states: &[(SendControl, Enabled)]);
}

/// The `qconvoy-receive` main window.
pub trait ReceiveView: WindowView {
    /// The connection fields.
    fn set_fields(&mut self, fields: &ReceiveFields);
    /// A row appended to the Received log.
    fn received_added(&mut self, row: &ReceivedRow);
    /// Rows removed from the Received log by id; the oldest leave when it is
    /// full.
    fn received_removed(&mut self, ids: &[u64]);
    /// Enabled state of every control.
    fn set_controls(&mut self, states: &[(ReceiveControl, Enabled)]);
}
