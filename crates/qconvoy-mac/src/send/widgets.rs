//! The Send window's controls (`layout.md`): the receiver, key and
//! sessions, the Files and Text tabs, the Details panel and the action
//! row, around the frame's switcher, fingerprint and status row.

use std::cell::RefCell;
use std::rc::Rc;

use objc2::Message;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSButton, NSControl, NSMenuItem, NSScrollView, NSTabView, NSTabViewItem, NSTextField,
    NSTextView, NSView,
};
use objc2_foundation::NSString;
use qconvoy_app::catalog;
use qconvoy_app::ink::Ink;
use qconvoy_app::keymap::{CommandId, Program, display};
use qconvoy_app::labels::{self, Control, Part};
use qconvoy_app::send::change::Rows;
use qconvoy_app::send::{RowView, SendControl};

use super::Controller;
use crate::dialogs::text_area;
use crate::frame::Frame;
use crate::icons::Icon;
use crate::sys::{self, DropField, Flipped, Table, mtm};
use crate::widgets::{self, Weight};
use crate::{menus, table};

/// The tags of the Send controls.
pub mod tag {
    use crate::frame::PROGRAM_TAGS;
    /// The key file's Browse.
    pub const BROWSE_KEY: isize = PROGRAM_TAGS;
    /// The Sessions drop-down.
    pub const SESSIONS: isize = PROGRAM_TAGS + 1;
    /// The receiver host field.
    pub const HOST: isize = PROGRAM_TAGS + 2;
    /// The port field.
    pub const PORT: isize = PROGRAM_TAGS + 3;
}

/// The Send table's columns and their samples.
pub const COLUMNS: [(&str, &str); 4] = [
    (catalog::COLUMN_NAME, ""),
    (catalog::COLUMN_SIZE, catalog::SAMPLE_SIZE),
    (catalog::COLUMN_STATUS, catalog::SAMPLE_STATUS),
    (catalog::COLUMN_PROGRESS, catalog::SAMPLE_PROGRESS),
];

/// The Progress column.
pub const PROGRESS: usize = 3;

/// The commands of the table's context menu, in order.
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

/// The Send controls the view renders; the shared ones are in the frame.
pub struct Widgets {
    pub host: Retained<NSTextField>,
    pub colon: Retained<NSTextField>,
    pub port: Retained<NSTextField>,
    pub key: Retained<DropField>,
    pub browse: Retained<NSButton>,
    pub sessions_label: Retained<NSTextField>,
    pub sessions: Retained<objc2_app_kit::NSPopUpButton>,
    pub show_key: Retained<NSButton>,
    pub enter_key: Retained<NSButton>,
    pub labels: Vec<Retained<NSTextField>>,
    pub tabs: Retained<NSTabView>,
    pub files_page: Retained<Flipped>,
    pub text_page: Retained<Flipped>,
    pub scroll: Retained<NSScrollView>,
    pub table: Retained<Table>,
    pub rows: Rc<RefCell<Rows<RowView>>>,
    pub context: Vec<(CommandId, Retained<NSMenuItem>)>,
    pub add_files: Retained<NSButton>,
    pub add_folder: Retained<NSButton>,
    pub remove: Retained<NSButton>,
    pub delete: Retained<NSButton>,
    pub hint: Retained<NSTextField>,
    pub text_scroll: Retained<NSScrollView>,
    pub text: Retained<NSTextView>,
    pub queue_text: Retained<NSButton>,
    pub details_label: Retained<NSTextField>,
    pub details_scroll: Retained<NSScrollView>,
    pub details: Retained<NSTextView>,
    pub copy_details: Retained<NSButton>,
    pub test: Retained<NSButton>,
    pub send: Retained<NSButton>,
    pub cancel: Retained<NSButton>,
}

fn name(c: SendControl) -> &'static str {
    labels::label(Control::Send(c)).name
}

fn command_button(
    frame: &Frame<Controller>,
    text: &str,
    id: CommandId,
    icon: Option<Icon>,
) -> Retained<NSButton> {
    let b = widgets::button(text, icon);
    if let Some(i) = menus::command_index(Program::Send, id) {
        sys::bind(&b, &frame.target, menus::tag(i));
    }
    b
}

fn command(frame: &Frame<Controller>, id: CommandId, icon: Icon) -> Retained<NSButton> {
    command_button(frame, &display(catalog::command(id)), id, Some(icon))
}

/// A text view in a scroll view whose vertical scroll bar shows only while
/// the text overflows.
fn text_view(editable: bool) -> (Retained<NSScrollView>, Retained<NSTextView>) {
    let (scroll, view) = text_area("");
    let view = view.unwrap_or_else(|| NSTextView::new(mtm()));
    view.setEditable(editable);
    view.setRichText(false);
    view.setAllowsUndo(editable);
    (scroll, view)
}

fn page(views: &[&NSView]) -> Retained<Flipped> {
    let p = Flipped::new();
    for v in views {
        p.addSubview(v);
    }
    p
}

fn tab(tabs: &NSTabView, title: &str, view: &NSView, first: &NSView) {
    let item = NSTabViewItem::new();
    item.setLabel(&NSString::from_str(title));
    item.setView(Some(view));
    item.setInitialFirstResponder(Some(first));
    tabs.addTabViewItem(&item);
}

impl Widgets {
    /// Builds the Send controls into `frame`'s window.
    pub fn build(frame: &Rc<Frame<Controller>>) -> Widgets {
        let host = widgets::field();
        host.setTag(tag::HOST);
        let colon = widgets::label(catalog::PORT_SEPARATOR);
        let port = widgets::field();
        port.setTag(tag::PORT);
        crate::sys::placeholder::set(&port, Some(name(SendControl::PortField)));
        let key = DropField::new();
        widgets::read_only_field(&key);
        let browse = widgets::button(catalog::BROWSE, Some(Icon::Open));
        sys::bind(&browse, &frame.target, tag::BROWSE_KEY);
        let sessions_label = widgets::label(name(SendControl::SessionsField));
        let sessions = widgets::popup();
        for n in 1..=4 {
            sessions.addItemWithTitle(&NSString::from_str(&n.to_string()));
        }
        sys::bind(&sessions, &frame.target, tag::SESSIONS);
        sys::title_element(&sessions, &sessions_label);
        let show_key = command(frame, CommandId::ShowKey, Icon::Reveal);
        let enter_key = command(frame, CommandId::EnterKey, Icon::Paste);

        let label_texts = [
            name(SendControl::ProfileSwitcher),
            name(SendControl::HostField),
            name(SendControl::KeyField),
            labels::label(Control::Part(Part::Fingerprint)).name,
        ];
        let labels: Vec<Retained<NSTextField>> =
            label_texts.iter().map(|t| widgets::label(t)).collect();
        for (l, field) in labels.iter().zip([
            frame.profiles.as_ref() as &NSView,
            host.as_ref(),
            key.as_ref(),
            frame.fingerprint.as_ref(),
        ]) {
            l.setAlignment(objc2_app_kit::NSTextAlignment::Right);
            sys::title_element(field, l);
        }

        let (scroll, table) = table::new(&COLUMNS);
        table.setAllowsMultipleSelection(true);
        widgets::describe(&table, Control::Part(Part::SendTable));
        let (menu, context) = menus::context(Program::Send, &CONTEXT, &frame.target);
        sys::set_menu(&table, &menu);
        let add_files = command(frame, CommandId::AddFiles, Icon::Add);
        let add_folder = command(frame, CommandId::AddFolder, Icon::Open);
        let remove = command(frame, CommandId::RemoveSelected, Icon::Remove);
        let delete = command(frame, CommandId::DeleteRows, Icon::Clear);
        let hint = widgets::cut_label(catalog::DROP_HINT);
        hint.setTextColor(Some(&sys::ink::color(Ink::Hint)));
        let files_page = page(&[&scroll, &add_files, &add_folder, &remove, &delete, &hint]);

        let (text_scroll, text) = text_view(true);
        widgets::describe(&text, Control::Part(Part::TextField));
        let queue_text = command(frame, CommandId::QueueText, Icon::Add);
        let text_page = page(&[&text_scroll, &queue_text]);

        let tabs = NSTabView::new(mtm());
        tab(&tabs, catalog::TAB_FILES, &files_page, &table);
        tab(&tabs, catalog::TAB_TEXT, &text_page, &text);
        tabs.setFont(&widgets::font(Weight::Body));
        widgets::describe(&tabs, Control::Part(Part::SendTabs));

        let details_label = widgets::label(labels::label(Control::Part(Part::Details)).name);
        details_label.setFont(Some(&widgets::font(Weight::Bold)));
        widgets::zoomed(&details_label, Weight::Bold);
        let (details_scroll, details) = text_view(false);
        widgets::describe(&details, Control::Part(Part::Details));
        let copy_details = command_button(
            frame,
            catalog::COPY,
            CommandId::CopyDetails,
            Some(Icon::Copy),
        );

        let test = command(frame, CommandId::TestConnection, Icon::Reload);
        let send = command(frame, CommandId::Send, Icon::Send);
        let cancel = command(frame, CommandId::Cancel, Icon::Stop);

        let w = Widgets {
            host,
            colon,
            port,
            key,
            browse,
            sessions_label,
            sessions,
            show_key,
            enter_key,
            labels,
            tabs,
            files_page,
            text_page,
            scroll,
            table,
            rows: Rc::default(),
            context,
            add_files,
            add_folder,
            remove,
            delete,
            hint,
            text_scroll,
            text,
            queue_text,
            details_label,
            details_scroll,
            details,
            copy_details,
            test,
            send,
            cancel,
        };
        for v in w.views() {
            frame.content.addSubview(&v);
        }
        for (c, control) in w.controls(&frame.profiles) {
            widgets::describe(&control, Control::Send(c));
        }
        w
    }

    /// The views in the window's content view, in reading order.
    fn views(&self) -> Vec<Retained<NSView>> {
        let mut out: Vec<Retained<NSView>> = self
            .labels
            .iter()
            .map(|l| Retained::into_super(Retained::into_super(l.clone())))
            .collect();
        for v in [
            self.host.as_ref() as &NSView,
            &self.colon,
            &self.port,
            &self.key,
            &self.browse,
            &self.sessions_label,
            &self.sessions,
            &self.show_key,
            &self.enter_key,
            &self.tabs,
            &self.details_label,
            &self.details_scroll,
            &self.copy_details,
            &self.test,
            &self.send,
            &self.cancel,
        ] {
            out.push(v.retain());
        }
        out
    }

    /// The control of each Send control id that has one; `profiles` is
    /// the frame's switcher.
    pub fn controls(&self, profiles: &NSControl) -> Vec<(SendControl, Retained<NSControl>)> {
        let c = |v: &NSControl| v.retain();
        vec![
            (SendControl::HostField, c(&self.host)),
            (SendControl::PortField, c(&self.port)),
            (SendControl::SessionsField, c(&self.sessions)),
            (SendControl::KeyField, c(&self.key)),
            (SendControl::BrowseKey, c(&self.browse)),
            (SendControl::ShowKey, c(&self.show_key)),
            (SendControl::EnterKey, c(&self.enter_key)),
            (SendControl::ProfileSwitcher, c(profiles)),
            (SendControl::AddFiles, c(&self.add_files)),
            (SendControl::AddFolder, c(&self.add_folder)),
            (SendControl::QueueText, c(&self.queue_text)),
            (SendControl::RemoveSelected, c(&self.remove)),
            (SendControl::DeleteRows, c(&self.delete)),
            (SendControl::CopyDetails, c(&self.copy_details)),
            (SendControl::TestConnection, c(&self.test)),
            (SendControl::Send, c(&self.send)),
            (SendControl::Cancel, c(&self.cancel)),
        ]
    }

    /// The text of the Text tab.
    pub fn text(&self) -> String {
        self.text.string().to_string()
    }

    /// Indices of the selected rows, ascending.
    pub fn selected(&self) -> Vec<usize> {
        table::selected(&self.table)
    }
}
