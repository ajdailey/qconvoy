//! The Send window's widgets and their layout (`layout.md`): the connection
//! fields, the Files and Text tabs, the Details panel and the action row,
//! inside the shared [`Chrome`].

use std::cell::RefCell;

use gtk4::accessible::Property;
use gtk4::prelude::*;
use gtk4::{gio, glib};
use qconvoy_app::catalog;
use qconvoy_app::keymap::{CommandId, Program, display};
use qconvoy_app::labels::{self, Control, Part};
use qconvoy_app::send::SendControl;

use super::drag::{self, Drag};
use super::row::RowObject;
use crate::frame::Chrome;
use crate::icons::{Icon, button};
use crate::selection::RowSelection;
use crate::table::text_column;
use crate::widgets::{describe, field_label, path_field, row as row_box};

/// The Send widgets the view renders; the shared ones are in the frame.
pub struct Widgets {
    pub host: gtk4::Entry,
    pub port: gtk4::Entry,
    pub sessions: gtk4::DropDown,
    pub key: gtk4::Entry,
    pub browse: gtk4::Button,
    pub show_key: gtk4::Button,
    pub enter_key: gtk4::Button,
    pub tabs: gtk4::Notebook,
    store: RefCell<gio::ListStore>,
    held: RefCell<Vec<gio::ListStore>>,
    pub selection: RowSelection,
    pub table: gtk4::ColumnView,
    pub table_scroll: gtk4::ScrolledWindow,
    pub drop_line: gtk4::Box,
    pub context: gtk4::PopoverMenu,
    pub add_files: gtk4::Button,
    pub add_folder: gtk4::Button,
    pub remove: gtk4::Button,
    pub delete: gtk4::Button,
    pub text: gtk4::TextView,
    pub queue_text: gtk4::Button,
    pub details: gtk4::Label,
    pub copy_details: gtk4::Button,
    pub test: gtk4::Button,
    pub send: gtk4::Button,
    pub cancel: gtk4::Button,
}

/// The Send table's columns and their samples (`table::fit_columns_later`).
pub const COLUMNS: [(&str, &str); 4] = [
    (catalog::COLUMN_NAME, ""),
    (catalog::COLUMN_SIZE, catalog::SAMPLE_SIZE),
    (catalog::COLUMN_STATUS, catalog::SAMPLE_STATUS),
    (catalog::COLUMN_PROGRESS, catalog::SAMPLE_PROGRESS),
];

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

fn name(c: SendControl) -> &'static str {
    labels::label(Control::Send(c)).name
}

fn command_label(id: CommandId) -> String {
    display(catalog::command(id))
}

fn progress_column() -> gtk4::ColumnViewColumn {
    let factory = gtk4::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(item) = item.downcast_ref::<gtk4::ListItem>() else {
            return;
        };
        let bar = gtk4::ProgressBar::new();
        bar.set_valign(gtk4::Align::Center);
        item.set_child(Some(&bar));
        let row = item.property_expression("item");
        row.chain_property::<RowObject>("fraction")
            .bind(&bar, "fraction", gtk4::Widget::NONE);
        row.chain_property::<RowObject>("sending")
            .bind(&bar, "visible", gtk4::Widget::NONE);
        // GTK exposes the fraction from 0 to 1; the text reads as the
        // Progress column of the other frontends.
        bar.connect_fraction_notify(|bar| {
            bar.update_property(&[
                Property::ValueMin(0.0),
                Property::ValueMax(1.0),
                Property::ValueNow(bar.fraction()),
                Property::ValueText(&catalog::fraction_text(bar.fraction())),
            ]);
        });
    });
    gtk4::ColumnViewColumn::new(Some(catalog::COLUMN_PROGRESS), Some(factory))
}

/// Rows named by `labels::send_row`: a screen reader reads a row as file,
/// state and progress. The name is computed for shown rows only, so a large
/// add pays nothing for it.
fn row_factory() -> gtk4::SignalListItemFactory {
    let factory = gtk4::SignalListItemFactory::new();
    factory.connect_setup(|_, row| {
        let Some(row) = row.downcast_ref::<gtk4::ColumnViewRow>() else {
            return;
        };
        let item = row.property_expression("item");
        let parts = [
            item.chain_property::<RowObject>("name"),
            item.chain_property::<RowObject>("status"),
            item.chain_property::<RowObject>("fraction"),
            item.chain_property::<RowObject>("sending"),
        ];
        let name = gtk4::ClosureExpression::new::<String>(
            parts,
            glib::closure!(|_: Option<glib::Object>,
                            name: String,
                            status: String,
                            fraction: f64,
                            sending: bool|
             -> String {
                labels::send_row(&name, &status, sending.then_some(fraction))
            }),
        );
        name.bind(row, "accessible-label", gtk4::Widget::NONE);
    });
    factory
}

impl Widgets {
    /// Builds the Send widgets into `chrome`'s window; `drag` registers the
    /// table's cells for the row drag.
    pub fn build(chrome: &Chrome, drag: &Drag) -> Widgets {
        let icons = &chrome.icons;
        let host = gtk4::Entry::new();
        host.set_hexpand(true);
        host.set_width_chars(16);
        let port = gtk4::Entry::new();
        port.set_input_purpose(gtk4::InputPurpose::Digits);
        port.set_width_chars(6);
        port.set_max_width_chars(6);
        port.set_max_length(5);
        port.set_halign(gtk4::Align::Start);
        let sessions = gtk4::DropDown::from_strings(&["1", "2", "3", "4"]);
        sessions.set_halign(gtk4::Align::Start);
        let key = path_field();
        let browse = button(icons, Some(Icon::Open), catalog::BROWSE);
        let show_key = button(
            icons,
            Some(Icon::Reveal),
            &command_label(CommandId::ShowKey),
        );
        let enter_key = button(
            icons,
            Some(Icon::Paste),
            &command_label(CommandId::EnterKey),
        );

        let grid = gtk4::Grid::new();
        grid.set_row_spacing(crate::widgets::UNIT.unsigned_abs());
        grid.set_column_spacing(crate::widgets::UNIT.unsigned_abs());
        // An inline label and its field end at the field column's edge.
        let host_cell = row_box(&[
            host.upcast_ref(),
            crate::widgets::port_separator(&port, name(SendControl::PortField)).upcast_ref(),
            port.upcast_ref(),
        ]);
        let narrow = gtk4::SizeGroup::new(gtk4::SizeGroupMode::Horizontal);
        narrow.add_widget(&port);
        narrow.add_widget(&sessions);
        let fingerprint_cell = row_box(&[
            chrome.fingerprint.upcast_ref(),
            field_label(name(SendControl::SessionsField), &sessions).upcast_ref(),
            sessions.upcast_ref(),
        ]);
        // Show Key and Enter Key follow the fingerprint, as Generate Key and
        // Export Key do on Receive, so Browse stays alone in its column.
        let fields: [(&str, &gtk4::Widget, &gtk4::Widget, Vec<&gtk4::Widget>); 4] = [
            (
                name(SendControl::ProfileSwitcher),
                chrome.profiles.upcast_ref(),
                chrome.profiles.upcast_ref(),
                Vec::new(),
            ),
            (
                name(SendControl::HostField),
                host_cell.upcast_ref(),
                host.upcast_ref(),
                Vec::new(),
            ),
            (
                name(SendControl::KeyField),
                key.upcast_ref(),
                key.upcast_ref(),
                vec![browse.upcast_ref()],
            ),
            (
                labels::label(Control::Part(Part::Fingerprint)).name,
                fingerprint_cell.upcast_ref(),
                chrome.fingerprint.upcast_ref(),
                vec![show_key.upcast_ref(), enter_key.upcast_ref()],
            ),
        ];
        // Attached row by row, so Tab follows the rows.
        for (row, (text, cell, field, after)) in (0..).zip(fields) {
            grid.attach(&field_label(text, field), 0, row, 1, 1);
            grid.attach(cell, 1, row, 1, 1);
            if !after.is_empty() {
                grid.attach(&row_box(&after), 2, row, 1, 1);
            }
        }

        crate::widgets::same_height(&[
            chrome.profiles.upcast_ref(),
            host.upcast_ref(),
            port.upcast_ref(),
            key.upcast_ref(),
            browse.upcast_ref(),
            show_key.upcast_ref(),
            enter_key.upcast_ref(),
            sessions.upcast_ref(),
            chrome.fingerprint.upcast_ref(),
        ]);
        let store = gio::ListStore::new::<RowObject>();
        let selection = RowSelection::new(&store);
        let table = gtk4::ColumnView::new(Some(selection.clone()));
        let model: gtk4::SelectionModel = selection.clone().upcast();
        for (title, property, expand) in [
            (catalog::COLUMN_NAME, "name", true),
            (catalog::COLUMN_SIZE, "size", false),
            (catalog::COLUMN_STATUS, "status", false),
        ] {
            let on_cell = Some(drag.on_cell(&model));
            table.append_column(&text_column::<RowObject>(
                title, property, expand, &model, on_cell,
            ));
        }
        table.append_column(&progress_column());
        table.set_row_factory(Some(&row_factory()));
        crate::table::fit_columns_later(&table, &COLUMNS);
        describe(&table, Control::Part(Part::SendTable));
        let context = crate::table::context_menu(Program::Send, &CONTEXT, &table);
        // With no row the scrolled window takes the Tab stop in the table's
        // place, so it carries the table's name; GTK 4.14 exposes no name
        // for its default role.
        let table_scroll = gtk4::ScrolledWindow::builder()
            .accessible_role(gtk4::AccessibleRole::Group)
            .build();
        describe(&table_scroll, Control::Part(Part::SendTable));
        table_scroll.set_child(Some(&table));
        table_scroll.set_vexpand(true);
        table_scroll.set_min_content_height(crate::widgets::TABLE_MIN);
        let drop_line = drag::drop_line();
        let overlay = gtk4::Overlay::new();
        overlay.set_child(Some(&table_scroll));
        overlay.add_overlay(&drop_line);
        drag::style();
        let add_files = button(icons, Some(Icon::Add), &command_label(CommandId::AddFiles));
        let add_folder = button(
            icons,
            Some(Icon::Open),
            &command_label(CommandId::AddFolder),
        );
        let remove = button(
            icons,
            Some(Icon::Remove),
            &command_label(CommandId::RemoveSelected),
        );
        let delete = button(
            icons,
            Some(Icon::Clear),
            &command_label(CommandId::DeleteRows),
        );
        let hint = gtk4::Label::new(Some(catalog::DROP_HINT));
        hint.add_css_class("dim-label");
        hint.set_hexpand(true);
        hint.set_xalign(0.0);
        let files = crate::widgets::page();
        files.append(&overlay);
        files.append(&row_box(&[
            add_files.upcast_ref(),
            add_folder.upcast_ref(),
            remove.upcast_ref(),
            delete.upcast_ref(),
            hint.upcast_ref(),
        ]));

        let text = gtk4::TextView::new();
        text.set_wrap_mode(gtk4::WrapMode::WordChar);
        text.set_monospace(true);
        describe(&text, Control::Part(Part::TextField));
        let text_scroll = gtk4::ScrolledWindow::new();
        text_scroll.set_child(Some(&text));
        text_scroll.set_vexpand(true);
        let queue_text = button(icons, Some(Icon::Add), &command_label(CommandId::QueueText));
        let text_page = crate::widgets::page();
        text_page.append(&text_scroll);
        text_page.append(&row_box(&[queue_text.upcast_ref()]));

        let tabs = gtk4::Notebook::new();
        tabs.append_page(&files, Some(&gtk4::Label::new(Some(catalog::TAB_FILES))));
        tabs.append_page(&text_page, Some(&gtk4::Label::new(Some(catalog::TAB_TEXT))));
        tabs.set_vexpand(true);
        describe(&tabs, Control::Part(Part::SendTabs));

        let details = gtk4::Label::new(None);
        details.set_xalign(0.0);
        details.set_yalign(0.0);
        details.set_wrap(true);
        details.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
        details.set_selectable(true);
        details.set_hexpand(true);
        details.set_height_request(64);
        describe(&details, Control::Part(Part::Details));
        let copy_details = button(icons, Some(Icon::Copy), catalog::COPY);
        let details_box = row_box(&[details.upcast_ref(), copy_details.upcast_ref()]);
        copy_details.set_valign(gtk4::Align::Start);
        let details_frame =
            gtk4::Frame::new(Some(labels::label(Control::Part(Part::Details)).name));
        details_frame.set_child(Some(&details_box));

        let test = button(
            icons,
            Some(Icon::Reload),
            &command_label(CommandId::TestConnection),
        );
        let send = button(icons, Some(Icon::Send), &command_label(CommandId::Send));
        send.add_css_class("suggested-action");
        let cancel = button(icons, Some(Icon::Stop), &command_label(CommandId::Cancel));
        let pair = gtk4::SizeGroup::new(gtk4::SizeGroupMode::Horizontal);
        pair.add_widget(&send);
        pair.add_widget(&cancel);
        let spacer = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        let actions_row = row_box(&[
            test.upcast_ref(),
            spacer.upcast_ref(),
            send.upcast_ref(),
            cancel.upcast_ref(),
        ]);

        let body = gtk4::Box::new(gtk4::Orientation::Vertical, crate::widgets::GROUP);
        body.append(&grid);
        body.append(&tabs);
        body.append(&details_frame);
        body.append(&actions_row);
        chrome.set_body(&body);

        let w = Widgets {
            host,
            port,
            sessions,
            key,
            browse,
            show_key,
            enter_key,
            tabs,
            store: RefCell::new(store),
            held: RefCell::default(),
            selection,
            table,
            table_scroll,
            drop_line,
            context,
            add_files,
            add_folder,
            remove,
            delete,
            text,
            queue_text,
            details,
            copy_details,
            test,
            send,
            cancel,
        };
        for (c, widget) in w.controls(&chrome.profiles) {
            describe(widget, Control::Send(c));
        }
        w
    }

    /// The widget of each Send control that has one; `profiles` is the
    /// frame's switcher.
    pub fn controls<'a>(
        &'a self,
        profiles: &'a gtk4::DropDown,
    ) -> Vec<(SendControl, &'a gtk4::Widget)> {
        vec![
            (SendControl::HostField, self.host.upcast_ref()),
            (SendControl::PortField, self.port.upcast_ref()),
            (SendControl::SessionsField, self.sessions.upcast_ref()),
            (SendControl::KeyField, self.key.upcast_ref()),
            (SendControl::BrowseKey, self.browse.upcast_ref()),
            (SendControl::ShowKey, self.show_key.upcast_ref()),
            (SendControl::EnterKey, self.enter_key.upcast_ref()),
            (SendControl::ProfileSwitcher, profiles.upcast_ref()),
            (SendControl::AddFiles, self.add_files.upcast_ref()),
            (SendControl::AddFolder, self.add_folder.upcast_ref()),
            (SendControl::QueueText, self.queue_text.upcast_ref()),
            (SendControl::RemoveSelected, self.remove.upcast_ref()),
            (SendControl::DeleteRows, self.delete.upcast_ref()),
            (SendControl::CopyDetails, self.copy_details.upcast_ref()),
            (SendControl::TestConnection, self.test.upcast_ref()),
            (SendControl::Send, self.send.upcast_ref()),
            (SendControl::Cancel, self.cancel.upcast_ref()),
        ]
    }

    /// The text of the Text tab.
    pub fn text(&self) -> String {
        let buf = self.text.buffer();
        buf.text(&buf.start_iter(), &buf.end_iter(), false)
            .to_string()
    }

    /// The table's rows.
    pub fn store(&self) -> gio::ListStore {
        self.store.borrow().clone()
    }

    /// Shows an empty store in the table and holds the rows of the one it
    /// showed until [`Self::release`] drops them; true when none were held.
    pub fn swap_store(&self) -> bool {
        let empty = gio::ListStore::new::<RowObject>();
        let old = self.store.replace(empty.clone());
        self.selection.set_model(&empty);
        let mut held = self.held.borrow_mut();
        held.push(old);
        held.len() == 1
    }

    /// Drops up to `max` held rows, last first; true while rows remain held.
    pub fn release(&self, max: u32) -> bool {
        let Some(old) = self.held.borrow().last().cloned() else {
            return false;
        };
        let n = old.n_items();
        let k = n.min(max);
        old.splice(n.saturating_sub(k), k, &[] as &[glib::Object]);
        let mut held = self.held.borrow_mut();
        held.retain(|s| s.n_items() > 0);
        !held.is_empty()
    }

    /// Rows removed from the table and not yet released.
    pub fn held(&self) -> u32 {
        self.held
            .borrow()
            .iter()
            .fold(0u32, |n, s| n.saturating_add(s.n_items()))
    }

    /// Indices of the selected rows.
    pub fn selected(&self) -> Vec<usize> {
        crate::table::selected(&self.selection)
            .into_iter()
            .filter_map(|i| usize::try_from(i).ok())
            .collect()
    }
}
