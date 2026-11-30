//! The Send window's controls, their order and their layout (`layout.md`):
//! the connection fields, the Files and Text tabs, the Details panel and the
//! action row.

use qconvoy_app::catalog;
use qconvoy_app::fields::MAX_SESSIONS;
use qconvoy_app::keymap::CommandId;
use qconvoy_app::labels::{self, Control, Part};
use qconvoy_app::send::{MAX_TEXT, SendControl};

use crate::frame::{Frame, FrameController};
use crate::icons::Icon;
use crate::sys::controls::{self, Column, Kind};
use crate::sys::{Hwnd, rows, theme, window};

/// Every Send control.
#[allow(missing_docs, reason = "each field is its control")]
pub struct Widgets {
    pub labels: Vec<(Hwnd, &'static str)>,
    pub host: Hwnd,
    pub port: Hwnd,
    pub key: Hwnd,
    pub browse: Hwnd,
    pub show_key: Hwnd,
    pub enter_key: Hwnd,
    pub sessions: Hwnd,
    pub tabs: Hwnd,
    pub table: Hwnd,
    pub add_files: Hwnd,
    pub add_folder: Hwnd,
    pub remove: Hwnd,
    pub delete: Hwnd,
    pub hint: Hwnd,
    pub text_label: Hwnd,
    pub text: Hwnd,
    pub queue_text: Hwnd,
    pub details_label: Hwnd,
    pub details: Hwnd,
    pub copy_details: Hwnd,
    pub test: Hwnd,
    pub send: Hwnd,
    pub cancel: Hwnd,
}

/// The Send table's context menu.
pub const CONTEXT: [CommandId; 8] = [
    CommandId::RemoveSelected,
    CommandId::DeleteRows,
    CommandId::MoveUp,
    CommandId::MoveDown,
    CommandId::MoveToTop,
    CommandId::MoveToBottom,
    CommandId::CopyDetails,
    CommandId::ShowInFolder,
];

/// The labels in [`Widgets::labels`] order.
pub(super) const PROFILE: usize = 0;
pub(super) const HOST: usize = 1;
pub(super) const PORT: usize = 2;
pub(super) const KEY: usize = 3;
pub(super) const FINGERPRINT: usize = 4;
pub(super) const SESSIONS: usize = 5;

fn name(c: SendControl) -> &'static str {
    labels::label(Control::Send(c)).name
}

fn part(p: Part) -> &'static str {
    labels::label(Control::Part(p)).name
}

pub(super) fn command_label(id: CommandId) -> &'static str {
    catalog::command(id)
}

impl Widgets {
    /// Builds the controls in `frame`'s window, in reading order.
    pub fn build<C: FrameController>(frame: &Frame<C>) -> Widgets {
        let mut id = 100u16;
        let mut next = || {
            id = id.saturating_add(1);
            id
        };
        let mut labels = Vec::new();
        let mut label = |frame: &Frame<C>, text: &'static str, id: u16| {
            let l = frame.add(Kind::FieldLabel, id, text);
            labels.push((l, text));
            l
        };
        let l_profile = label(frame, name(SendControl::ProfileSwitcher), next());
        let l_host = label(frame, name(SendControl::HostField), next());
        let host = frame.add(Kind::Edit, next(), "");
        let l_port = label(frame, catalog::PORT_SEPARATOR, next());
        let port = frame.add(Kind::Edit, next(), "");
        controls::limit(port, 5);
        let l_key = label(frame, name(SendControl::KeyField), next());
        let key = frame.add(Kind::ReadOnly, next(), "");
        let browse = frame.add(Kind::Button, next(), catalog::BROWSE);
        let show_key = frame.add(Kind::Button, next(), command_label(CommandId::ShowKey));
        let enter_key = frame.add(Kind::Button, next(), command_label(CommandId::EnterKey));
        let l_fp = label(frame, part(Part::Fingerprint), next());
        let l_sessions = label(frame, name(SendControl::SessionsField), next());
        let sessions = frame.add(Kind::Combo, next(), "");
        let counts: Vec<String> = (1..=MAX_SESSIONS).map(|n| n.to_string()).collect();
        controls::set_items(sessions, &counts, Some(1));
        let tabs = frame.add(Kind::Tabs, next(), part(Part::SendTabs));
        rows::add_tabs(tabs, &[catalog::TAB_FILES, catalog::TAB_TEXT]);
        let table = frame.add(Kind::Table, next(), part(Part::SendTable));
        let add_files = frame.add(Kind::Button, next(), command_label(CommandId::AddFiles));
        let add_folder = frame.add(Kind::Button, next(), command_label(CommandId::AddFolder));
        let remove = frame.add(
            Kind::Button,
            next(),
            command_label(CommandId::RemoveSelected),
        );
        let delete = frame.add(Kind::Button, next(), command_label(CommandId::DeleteRows));
        let hint = frame.add(Kind::Text, next(), catalog::DROP_HINT);
        let text_label = frame.add(Kind::Label, next(), part(Part::TextField));
        let text = frame.add(Kind::TextArea, next(), "");
        controls::limit(text, MAX_TEXT);
        let queue_text = frame.add(Kind::Button, next(), command_label(CommandId::QueueText));
        let details_label = frame.add(Kind::Label, next(), part(Part::Details));
        let details = frame.add(Kind::Note, next(), "");
        let copy_details = frame.add(Kind::Button, next(), catalog::COPY);
        let test = frame.add(
            Kind::Button,
            next(),
            command_label(CommandId::TestConnection),
        );
        let send = frame.add(Kind::Button, next(), command_label(CommandId::Send));
        let cancel = frame.add(Kind::Button, next(), command_label(CommandId::Cancel));
        let w = Widgets {
            labels,
            host,
            port,
            key,
            browse,
            show_key,
            enter_key,
            sessions,
            tabs,
            table,
            add_files,
            add_folder,
            remove,
            delete,
            hint,
            text_label,
            text,
            queue_text,
            details_label,
            details,
            copy_details,
            test,
            send,
            cancel,
        };
        window::order(&[
            l_profile,
            frame.profiles,
            l_host,
            host,
            l_port,
            port,
            l_key,
            key,
            browse,
            l_fp,
            frame.fingerprint,
            l_sessions,
            sessions,
            show_key,
            enter_key,
            tabs,
            table,
            add_files,
            add_folder,
            remove,
            delete,
            hint,
            text_label,
            text,
            queue_text,
            details_label,
            details,
            copy_details,
            test,
            send,
            cancel,
            frame.status,
            frame.warning,
        ]);
        w.set_columns(frame);
        w.set_icons(frame);
        for (c, hwnd) in w.controls(frame) {
            frame.tip(hwnd, Control::Send(c), Ok(()));
        }
        frame.tip(tabs, Control::Part(Part::SendTabs), Ok(()));
        frame.tip(table, Control::Part(Part::SendTable), Ok(()));
        frame.tip(text, Control::Part(Part::TextField), Ok(()));
        frame.tip(details, Control::Part(Part::Details), Ok(()));
        frame.tips.set(hint, catalog::DROP_HINT);
        theme::set_accessible_name(browse, name(SendControl::BrowseKey));
        // The colon before it is not a name.
        theme::set_accessible_name(port, name(SendControl::PortField));
        controls::set_cue(port, name(SendControl::PortField));
        theme::set_accessible_name(table, part(Part::SendTable));
        theme::set_accessible_name(
            controls::header(table),
            &catalog::column_headers(part(Part::SendTable)),
        );
        w.show_tab(0);
        w
    }

    /// Every control with a `SendControl` state.
    pub fn controls<C: FrameController>(&self, frame: &Frame<C>) -> Vec<(SendControl, Hwnd)> {
        vec![
            (SendControl::HostField, self.host),
            (SendControl::PortField, self.port),
            (SendControl::SessionsField, self.sessions),
            (SendControl::KeyField, self.key),
            (SendControl::BrowseKey, self.browse),
            (SendControl::ShowKey, self.show_key),
            (SendControl::EnterKey, self.enter_key),
            (SendControl::ProfileSwitcher, frame.profiles),
            (SendControl::AddFiles, self.add_files),
            (SendControl::AddFolder, self.add_folder),
            (SendControl::QueueText, self.queue_text),
            (SendControl::RemoveSelected, self.remove),
            (SendControl::DeleteRows, self.delete),
            (SendControl::CopyDetails, self.copy_details),
            (SendControl::TestConnection, self.test),
            (SendControl::Send, self.send),
            (SendControl::Cancel, self.cancel),
        ]
    }

    /// The controls of tab `i`: 0 Files, 1 Text.
    fn page(&self, i: usize) -> Vec<Hwnd> {
        if i == 0 {
            vec![
                self.table,
                self.add_files,
                self.add_folder,
                self.remove,
                self.delete,
                self.hint,
            ]
        } else {
            vec![self.text_label, self.text, self.queue_text]
        }
    }

    /// Shows tab `i`'s controls and hides the other tab's.
    pub fn show_tab(&self, i: usize) {
        let i = i.min(1);
        if rows::selected_tab(self.tabs) != i {
            rows::select_tab(self.tabs, i);
        }
        for c in self.page(1 - i) {
            c.show(false);
        }
        for c in self.page(i) {
            c.show(true);
        }
    }

    /// The buttons with an icon, and the icon.
    pub fn icon_buttons(&self) -> [(Hwnd, Icon); 12] {
        [
            (self.browse, Icon::Open),
            (self.show_key, Icon::Reveal),
            (self.enter_key, Icon::Paste),
            (self.add_files, Icon::Add),
            (self.add_folder, Icon::Open),
            (self.remove, Icon::Remove),
            (self.delete, Icon::Clear),
            (self.queue_text, Icon::Add),
            (self.copy_details, Icon::Copy),
            (self.test, Icon::Reload),
            (self.send, Icon::Reload),
            (self.cancel, Icon::Stop),
        ]
    }

    /// Sets each button's icon from the frame's current set.
    pub fn set_icons<C: FrameController>(&self, frame: &Frame<C>) {
        let icons = frame.current.icons();
        for (b, icon) in self.icon_buttons() {
            icons.with_button(icon, |i| controls::set_button_icon(b, i));
        }
    }

    fn set_columns<C: FrameController>(&self, frame: &Frame<C>) {
        let t = frame.ui.borrow().m.text;
        let columns = [
            (catalog::COLUMN_NAME, 18),
            (catalog::COLUMN_SIZE, 5),
            (catalog::COLUMN_STATUS, 12),
            (catalog::COLUMN_PROGRESS, 7),
        ];
        let columns: Vec<Column<'_>> = columns
            .iter()
            .map(|(title, w)| Column {
                title,
                width: t.saturating_mul(*w),
            })
            .collect();
        controls::set_columns(self.table, &columns);
    }
}
