//! The Receive window's widgets and their layout (`layout.md`): the listen
//! address, the allow list, folders and key, the Received log with its buttons, and Receive
//! and Stop, inside the shared [`Chrome`].

use gtk4::gio;
use gtk4::prelude::*;
use qconvoy_app::catalog;
use qconvoy_app::keymap::{CommandId, Program, display};
use qconvoy_app::labels::{self, Control, Part};
use qconvoy_app::receive::{MAX_LOG, ReceiveControl};

use super::row::ReceivedObject;
use crate::frame::Chrome;
use crate::icons::{Icon, button, icon_button};
use crate::menus::action_name;
use crate::table::text_column;
use crate::widgets::{describe, field_label, path_field, row};

/// The Receive widgets the view renders; the shared ones are in the frame.
pub struct Widgets {
    pub bind: gtk4::Entry,
    pub port: gtk4::Entry,
    pub at_startup: gtk4::CheckButton,
    pub allow: gtk4::Entry,
    /// The error beside `allow`, hidden while there is none.
    pub allow_error: gtk4::Label,
    pub landing: gtk4::Entry,
    pub browse_landing: gtk4::Button,
    pub staging: gtk4::Entry,
    pub staging_reset: gtk4::Button,
    pub browse_staging: gtk4::Button,
    pub key: gtk4::Entry,
    pub browse_key: gtk4::Button,
    pub generate_key: gtk4::Button,
    pub export_key: gtk4::Button,
    pub store: gio::ListStore,
    pub selection: gtk4::MultiSelection,
    pub table: gtk4::ColumnView,
    pub table_scroll: gtk4::ScrolledWindow,
    pub context: gtk4::PopoverMenu,
    pub show_in_folder: gtk4::Button,
    pub copy_path: gtk4::Button,
    pub remove: gtk4::Button,
    pub no_open: gtk4::Label,
    pub log_row: gtk4::FlowBox,
    pub receive: gtk4::Button,
    pub stop: gtk4::Button,
}

/// The Received log's columns and their samples (`table::fit_columns_later`).
pub const COLUMNS: [(&str, &str); 4] = [
    (catalog::COLUMN_TIME, catalog::SAMPLE_TIME),
    (catalog::COLUMN_LANDED_AS, ""),
    (catalog::COLUMN_SIZE, catalog::SAMPLE_SIZE),
    (catalog::COLUMN_FROM, catalog::SAMPLE_FROM),
];

/// The commands of the Received log's context menu, in order.
pub const CONTEXT: [CommandId; 3] = [
    CommandId::ShowInFolder,
    CommandId::CopyPath,
    CommandId::RemoveFromLog,
];

fn name(c: ReceiveControl) -> &'static str {
    labels::label(Control::Receive(c)).name
}

fn command_label(id: CommandId) -> String {
    display(catalog::command(id))
}

impl Widgets {
    /// Builds the Receive widgets into `chrome`'s window.
    pub fn build(chrome: &Chrome) -> Widgets {
        let icons = &chrome.icons;
        let bind = gtk4::Entry::new();
        bind.set_hexpand(true);
        bind.set_width_chars(16);
        let port = gtk4::Entry::new();
        port.set_input_purpose(gtk4::InputPurpose::Digits);
        port.set_width_chars(6);
        port.set_max_width_chars(6);
        port.set_max_length(5);
        port.set_halign(gtk4::Align::Start);
        // The check box shows and toggles the menu's stateful action.
        let at_startup = gtk4::CheckButton::with_label(&command_label(CommandId::ReceiveAtStartup));
        at_startup.set_action_name(Some(&format!(
            "win.{}",
            action_name(CommandId::ReceiveAtStartup)
        )));
        let allow = gtk4::Entry::new();
        allow.set_hexpand(true);
        allow.set_width_chars(16);
        allow.set_placeholder_text(Some(catalog::ALLOW_ANY));
        let allow_error = gtk4::Label::new(None);
        allow_error.add_css_class("error");
        allow_error.set_xalign(0.0);
        allow_error.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        // Ellipsized past the button column's usual width, not widening it.
        allow_error.set_max_width_chars(24);
        allow_error.set_visible(false);
        let landing = path_field();
        let browse_landing = button(icons, Some(Icon::Open), catalog::BROWSE);
        let staging = path_field();
        let staging_reset = icon_button(icons, Icon::Clear, catalog::STAGING_RESET_HINT);
        let browse_staging = button(icons, Some(Icon::Open), catalog::BROWSE);
        let key = path_field();
        let browse_key = button(icons, Some(Icon::Open), catalog::BROWSE);
        let generate_key = button(
            icons,
            Some(Icon::Add),
            &command_label(CommandId::GenerateKey),
        );
        let export_key = button(
            icons,
            Some(Icon::Save),
            &command_label(CommandId::ExportKey),
        );

        let grid = gtk4::Grid::new();
        grid.set_row_spacing(crate::widgets::UNIT.unsigned_abs());
        grid.set_column_spacing(crate::widgets::UNIT.unsigned_abs());
        // The clear button ends the staging field's column, so its Browse
        // stays in the Browse column.
        let staging_cell = row(&[staging.upcast_ref(), staging_reset.upcast_ref()]);
        // Port and its field end at the field column's edge; the check box
        // starts the button column.
        let port_label = crate::widgets::port_separator(&port, name(ReceiveControl::PortField));
        let bind_cell = row(&[
            bind.upcast_ref(),
            port_label.upcast_ref(),
            port.upcast_ref(),
        ]);
        // The check box beside it is taller than a field.
        bind_cell.set_valign(gtk4::Align::Center);
        let fields: [(&str, &gtk4::Widget, Vec<&gtk4::Widget>); 7] = [
            (
                name(ReceiveControl::ProfileSwitcher),
                chrome.profiles.upcast_ref(),
                Vec::new(),
            ),
            (
                name(ReceiveControl::BindField),
                bind_cell.upcast_ref(),
                vec![at_startup.upcast_ref()],
            ),
            (
                name(ReceiveControl::AllowField),
                allow.upcast_ref(),
                vec![allow_error.upcast_ref()],
            ),
            (
                name(ReceiveControl::LandingField),
                landing.upcast_ref(),
                vec![browse_landing.upcast_ref()],
            ),
            (
                name(ReceiveControl::StagingField),
                staging_cell.upcast_ref(),
                vec![browse_staging.upcast_ref()],
            ),
            (
                name(ReceiveControl::KeyField),
                key.upcast_ref(),
                vec![browse_key.upcast_ref()],
            ),
            // Generate Key and Export Key follow the fingerprint, which they
            // change, so the key row's Browse stays in the Browse column.
            (
                labels::label(Control::Part(Part::Fingerprint)).name,
                chrome.fingerprint.upcast_ref(),
                vec![generate_key.upcast_ref(), export_key.upcast_ref()],
            ),
        ];
        for (line, (text, field, after)) in (0..).zip(fields) {
            let named: &gtk4::Widget = if field == staging_cell.upcast_ref::<gtk4::Widget>() {
                staging.upcast_ref()
            } else if field == bind_cell.upcast_ref::<gtk4::Widget>() {
                bind.upcast_ref()
            } else {
                field
            };
            grid.attach(&field_label(text, named), 0, line, 1, 1);
            grid.attach(field, 1, line, 1, 1);
            if !after.is_empty() {
                grid.attach(&row(&after), 2, line, 3, 1);
            }
        }

        crate::widgets::same_height(&[
            chrome.profiles.upcast_ref(),
            bind.upcast_ref(),
            port.upcast_ref(),
            allow.upcast_ref(),
            landing.upcast_ref(),
            browse_landing.upcast_ref(),
            staging.upcast_ref(),
            staging_reset.upcast_ref(),
            browse_staging.upcast_ref(),
            key.upcast_ref(),
            browse_key.upcast_ref(),
            generate_key.upcast_ref(),
            export_key.upcast_ref(),
            chrome.fingerprint.upcast_ref(),
        ]);
        let store = gio::ListStore::new::<ReceivedObject>();
        let selection = gtk4::MultiSelection::new(Some(store.clone()));
        let table = gtk4::ColumnView::new(Some(selection.clone()));
        let model: gtk4::SelectionModel = selection.clone().upcast();
        for (title, property, expand) in [
            (catalog::COLUMN_TIME, "time", false),
            (catalog::COLUMN_LANDED_AS, "name", true),
            (catalog::COLUMN_SIZE, "size", false),
            (catalog::COLUMN_FROM, "from", false),
        ] {
            table.append_column(&text_column::<ReceivedObject>(
                title, property, expand, &model, None,
            ));
        }
        crate::table::fit_columns_later(&table, &COLUMNS);
        describe(&table, Control::Part(Part::ReceivedLog));
        let context = crate::table::context_menu(Program::Receive, &CONTEXT, &table);
        // With no row the scrolled window takes the Tab stop in the log's
        // place, so it carries the log's name; GTK 4.14 exposes no name
        // for its default role.
        let table_scroll = gtk4::ScrolledWindow::builder()
            .accessible_role(gtk4::AccessibleRole::Group)
            .build();
        describe(&table_scroll, Control::Part(Part::ReceivedLog));
        table_scroll.set_child(Some(&table));
        table_scroll.set_vexpand(true);
        table_scroll.set_min_content_height(crate::widgets::TABLE_MIN);
        let heading = gtk4::Label::new(Some(catalog::RECEIVED_HEADING));
        heading.add_css_class("heading");
        heading.set_xalign(0.0);
        heading.set_hexpand(true);
        let cap = gtk4::Label::new(Some(&catalog::received_cap(MAX_LOG)));
        cap.add_css_class("dim-label");
        let show_in_folder = button(
            icons,
            Some(Icon::Reveal),
            &command_label(CommandId::ShowInFolder),
        );
        let copy_path = button(icons, Some(Icon::Copy), &command_label(CommandId::CopyPath));
        let remove = button(
            icons,
            Some(Icon::Remove),
            &command_label(CommandId::RemoveFromLog),
        );
        let no_open = gtk4::Label::new(Some(catalog::NO_OPEN_HINT));
        no_open.add_css_class("dim-label");
        no_open.set_hexpand(true);
        no_open.set_xalign(0.0);
        let receive = button(
            icons,
            Some(Icon::Reload),
            &command_label(CommandId::Receive),
        );
        receive.add_css_class("suggested-action");
        let stop = button(icons, Some(Icon::Stop), &command_label(CommandId::Stop));
        let pair = gtk4::SizeGroup::new(gtk4::SizeGroupMode::Horizontal);
        pair.add_widget(&receive);
        pair.add_widget(&stop);
        // The log buttons at the left, Receive and Stop at the right; the
        // hint shrinks to an ellipsis rather than push them. A window
        // narrower than both groups puts Receive and Stop on a row of their
        // own below, right-aligned.
        no_open.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        let left = row(&[
            show_in_folder.upcast_ref(),
            copy_path.upcast_ref(),
            remove.upcast_ref(),
            no_open.upcast_ref(),
        ]);
        left.set_hexpand(true);
        let right = row(&[receive.upcast_ref(), stop.upcast_ref()]);
        right.set_halign(gtk4::Align::End);
        let log_row = crate::widgets::wrap_row(&[left.upcast_ref(), right.upcast_ref()]);
        let log = gtk4::Box::new(gtk4::Orientation::Vertical, crate::widgets::UNIT);
        log.append(&row(&[heading.upcast_ref(), cap.upcast_ref()]));
        log.append(&table_scroll);
        log.append(&log_row);
        log.set_vexpand(true);

        let body = gtk4::Box::new(gtk4::Orientation::Vertical, crate::widgets::GROUP);
        body.append(&grid);
        body.append(&log);
        chrome.set_body(&body);

        let w = Widgets {
            bind,
            port,
            at_startup,
            allow,
            allow_error,
            landing,
            browse_landing,
            staging,
            staging_reset,
            browse_staging,
            key,
            browse_key,
            generate_key,
            export_key,
            store,
            selection,
            table,
            table_scroll,
            context,
            show_in_folder,
            copy_path,
            remove,
            no_open,
            log_row,
            receive,
            stop,
        };
        for (c, widget) in w.controls(&chrome.profiles) {
            describe(widget, Control::Receive(c));
        }
        w
    }

    /// The widget of each Receive control; `profiles` is the frame's
    /// switcher.
    pub fn controls<'a>(
        &'a self,
        profiles: &'a gtk4::DropDown,
    ) -> Vec<(ReceiveControl, &'a gtk4::Widget)> {
        vec![
            (ReceiveControl::BindField, self.bind.upcast_ref()),
            (ReceiveControl::PortField, self.port.upcast_ref()),
            (ReceiveControl::AllowField, self.allow.upcast_ref()),
            (ReceiveControl::LandingField, self.landing.upcast_ref()),
            (
                ReceiveControl::BrowseLanding,
                self.browse_landing.upcast_ref(),
            ),
            (ReceiveControl::StagingField, self.staging.upcast_ref()),
            (
                ReceiveControl::BrowseStaging,
                self.browse_staging.upcast_ref(),
            ),
            (ReceiveControl::KeyField, self.key.upcast_ref()),
            (ReceiveControl::BrowseKey, self.browse_key.upcast_ref()),
            (ReceiveControl::GenerateKey, self.generate_key.upcast_ref()),
            (ReceiveControl::ExportKey, self.export_key.upcast_ref()),
            (
                ReceiveControl::ReceiveAtStartup,
                self.at_startup.upcast_ref(),
            ),
            (ReceiveControl::ProfileSwitcher, profiles.upcast_ref()),
            (ReceiveControl::Receive, self.receive.upcast_ref()),
            (ReceiveControl::Stop, self.stop.upcast_ref()),
            (
                ReceiveControl::ShowInFolder,
                self.show_in_folder.upcast_ref(),
            ),
            (ReceiveControl::CopyPath, self.copy_path.upcast_ref()),
            (ReceiveControl::RemoveFromLog, self.remove.upcast_ref()),
        ]
    }

    /// Ids of the selected rows.
    pub fn selected(&self) -> Vec<u64> {
        crate::table::selected(&self.selection)
            .into_iter()
            .filter_map(|i| self.store.item(i).and_downcast::<ReceivedObject>())
            .map(|o| o.id())
            .collect()
    }

    /// The store position of the row `id`; rows are in id order.
    pub fn position(&self, id: u64) -> Option<u32> {
        let (mut lo, mut hi) = (0u32, self.store.n_items());
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let at = self
                .store
                .item(mid)
                .and_downcast::<ReceivedObject>()
                .map(|o| o.id())?;
            match at.cmp(&id) {
                std::cmp::Ordering::Equal => return Some(mid),
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
            }
        }
        None
    }
}
