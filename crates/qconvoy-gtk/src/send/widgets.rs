//! The Send window's widgets and their layout (`layout.md`): the profile
//! switcher and connection fields, the Files and Text tabs, the Details
//! panel, the action row and the status bar.

use gtk4::gio;
use gtk4::prelude::*;
use qconvoy_app::catalog;
use qconvoy_app::keymap::{CommandId, Program, display};
use qconvoy_app::labels::{self, Control, Part};
use qconvoy_app::send::SendControl;

use super::row::RowObject;
use crate::icons::{Icon, Icons, button};
use crate::menus::{self, Actions};

/// Every widget the view renders.
pub struct Widgets {
    pub window: gtk4::ApplicationWindow,
    pub actions: Actions,
    pub icons: Icons,
    pub profiles: gtk4::DropDown,
    pub profile_names: gtk4::StringList,
    pub host: gtk4::Entry,
    pub port: gtk4::Entry,
    pub sessions: gtk4::SpinButton,
    pub key: gtk4::Entry,
    pub browse: gtk4::Button,
    pub show_key: gtk4::Button,
    pub enter_key: gtk4::Button,
    pub fingerprint: gtk4::Label,
    pub tabs: gtk4::Notebook,
    pub store: gio::ListStore,
    pub selection: gtk4::MultiSelection,
    pub table: gtk4::ColumnView,
    pub table_scroll: gtk4::ScrolledWindow,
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
    pub status: gtk4::Label,
    pub warning: gtk4::Button,
}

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

/// Gives `widget` the accessible name and description of `control`.
pub fn describe(widget: &impl IsA<gtk4::Accessible>, control: Control) {
    let l = labels::label(control);
    widget.update_property(&[
        gtk4::accessible::Property::Label(l.name),
        gtk4::accessible::Property::Description(l.hint),
    ]);
}

fn field_label(text: &str, field: &impl IsA<gtk4::Accessible>) -> gtk4::Label {
    let l = gtk4::Label::new(Some(text));
    l.set_xalign(1.0);
    field.update_relation(&[gtk4::accessible::Relation::LabelledBy(&[l.upcast_ref()])]);
    l
}

/// A column of `property` text. A right click on a cell selects its row
/// unless the row is selected, so the context menu acts on it.
fn text_column(
    title: &str,
    property: &'static str,
    expand: bool,
    selection: &gtk4::MultiSelection,
) -> gtk4::ColumnViewColumn {
    let factory = gtk4::SignalListItemFactory::new();
    let selection = selection.downgrade();
    factory.connect_setup(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk4::ListItem>() else {
            return;
        };
        let label = gtk4::Label::new(None);
        label.set_xalign(0.0);
        label.set_ellipsize(gtk4::pango::EllipsizeMode::Middle);
        item.set_child(Some(&label));
        let text = item
            .property_expression("item")
            .chain_property::<RowObject>(property);
        text.bind(&label, "label", gtk4::Widget::NONE);
        // A truncated cell shows its full text.
        text.bind(&label, "tooltip-text", gtk4::Widget::NONE);
        let click = gtk4::GestureClick::new();
        click.set_button(gtk4::gdk::BUTTON_SECONDARY);
        let cell = item.downgrade();
        let selection = selection.clone();
        click.connect_pressed(move |_, _, _, _| {
            if let (Some(cell), Some(selection)) = (cell.upgrade(), selection.upgrade()) {
                let at = cell.position();
                if at != gtk4::INVALID_LIST_POSITION && !cell.is_selected() {
                    selection.select_item(at, true);
                }
            }
        });
        label.add_controller(click);
    });
    let column = gtk4::ColumnViewColumn::new(Some(title), Some(factory));
    column.set_expand(expand);
    column.set_resizable(true);
    column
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
    });
    let column = gtk4::ColumnViewColumn::new(Some(catalog::COLUMN_PROGRESS), Some(factory));
    column.set_fixed_width(140);
    column
}

fn row_box(children: &[&gtk4::Widget]) -> gtk4::Box {
    let b = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    for c in children {
        b.append(*c);
    }
    b
}

impl Widgets {
    /// Builds the window for `app`; `run` runs a command from its action.
    pub fn build(
        app: &gtk4::Application,
        run: std::rc::Rc<dyn Fn(CommandId)>,
        dark: bool,
    ) -> Widgets {
        let window = gtk4::ApplicationWindow::builder()
            .application(app)
            .title(catalog::text(catalog::Text::SendTitle))
            .icon_name("qconvoy")
            .default_width(900)
            .default_height(640)
            .build();
        window.add_css_class("qconvoy");
        let actions = Actions::new(Program::Send, &window, run);
        let icons = Icons::default();
        icons.reink(dark);
        let bar = gtk4::PopoverMenuBar::from_model(Some(&menus::menubar(Program::Send)));

        let profile_names = gtk4::StringList::new(&[]);
        let profiles = gtk4::DropDown::new(Some(profile_names.clone()), gtk4::Expression::NONE);
        let host = gtk4::Entry::new();
        host.set_hexpand(true);
        let port = gtk4::Entry::new();
        port.set_input_purpose(gtk4::InputPurpose::Digits);
        port.set_width_chars(6);
        port.set_max_length(5);
        let sessions = gtk4::SpinButton::with_range(1.0, 4.0, 1.0);
        let key = gtk4::Entry::new();
        key.set_editable(false);
        key.set_hexpand(true);
        let browse = button(&icons, Some(Icon::Open), catalog::BROWSE);
        let show_key = button(
            &icons,
            Some(Icon::Reveal),
            &command_label(CommandId::ShowKey),
        );
        let enter_key = button(
            &icons,
            Some(Icon::Paste),
            &command_label(CommandId::EnterKey),
        );
        let fingerprint = gtk4::Label::new(None);
        fingerprint.set_xalign(0.0);
        fingerprint.set_selectable(true);
        describe(&fingerprint, Control::Part(Part::Fingerprint));

        let grid = gtk4::Grid::new();
        grid.set_row_spacing(6);
        grid.set_column_spacing(6);
        let fields: [(&str, &gtk4::Widget); 4] = [
            (name(SendControl::ProfileSwitcher), profiles.upcast_ref()),
            (name(SendControl::HostField), host.upcast_ref()),
            (name(SendControl::KeyField), key.upcast_ref()),
            (
                labels::label(Control::Part(Part::Fingerprint)).name,
                fingerprint.upcast_ref(),
            ),
        ];
        for (row, (text, field)) in (0..).zip(fields) {
            grid.attach(&field_label(text, field), 0, row, 1, 1);
            grid.attach(field, 1, row, 1, 1);
        }
        grid.attach(
            &field_label(name(SendControl::PortField), &port),
            2,
            1,
            1,
            1,
        );
        grid.attach(&port, 3, 1, 1, 1);
        grid.attach(
            &row_box(&[
                browse.upcast_ref(),
                show_key.upcast_ref(),
                enter_key.upcast_ref(),
            ]),
            2,
            2,
            2,
            1,
        );
        grid.attach(
            &field_label(name(SendControl::SessionsField), &sessions),
            2,
            3,
            1,
            1,
        );
        grid.attach(&sessions, 3, 3, 1, 1);

        let store = gio::ListStore::new::<RowObject>();
        let selection = gtk4::MultiSelection::new(Some(store.clone()));
        let table = gtk4::ColumnView::new(Some(selection.clone()));
        table.append_column(&text_column(catalog::COLUMN_NAME, "name", true, &selection));
        table.append_column(&text_column(
            catalog::COLUMN_SIZE,
            "size",
            false,
            &selection,
        ));
        table.append_column(&text_column(
            catalog::COLUMN_STATUS,
            "status",
            false,
            &selection,
        ));
        table.append_column(&progress_column());
        describe(&table, Control::Part(Part::SendTable));
        let context = gtk4::PopoverMenu::from_model(Some(&menus::context(Program::Send, &CONTEXT)));
        context.set_parent(&table);
        context.set_has_arrow(false);
        context.set_halign(gtk4::Align::Start);
        let unparent = context.clone();
        table.connect_destroy(move |_| unparent.unparent());
        let table_scroll = gtk4::ScrolledWindow::new();
        table_scroll.set_child(Some(&table));
        table_scroll.set_vexpand(true);
        let add_files = button(&icons, Some(Icon::Add), &command_label(CommandId::AddFiles));
        let add_folder = button(
            &icons,
            Some(Icon::Open),
            &command_label(CommandId::AddFolder),
        );
        let remove = button(
            &icons,
            Some(Icon::Remove),
            &command_label(CommandId::RemoveSelected),
        );
        let delete = button(
            &icons,
            Some(Icon::Clear),
            &command_label(CommandId::DeleteRows),
        );
        let hint = gtk4::Label::new(Some(catalog::DROP_HINT));
        hint.add_css_class("dim-label");
        hint.set_hexpand(true);
        hint.set_xalign(1.0);
        let files = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
        files.append(&table_scroll);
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
        let queue_text = button(
            &icons,
            Some(Icon::Add),
            &command_label(CommandId::QueueText),
        );
        let text_page = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
        text_page.append(&text_scroll);
        text_page.append(&row_box(&[queue_text.upcast_ref()]));

        let tabs = gtk4::Notebook::new();
        tabs.append_page(&files, Some(&gtk4::Label::new(Some(catalog::TAB_FILES))));
        tabs.append_page(&text_page, Some(&gtk4::Label::new(Some(catalog::TAB_TEXT))));
        tabs.set_vexpand(true);

        let details = gtk4::Label::new(None);
        details.set_xalign(0.0);
        details.set_yalign(0.0);
        details.set_wrap(true);
        details.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
        details.set_selectable(true);
        details.set_hexpand(true);
        details.set_height_request(64);
        describe(&details, Control::Part(Part::Details));
        let copy_details = button(&icons, Some(Icon::Copy), catalog::COPY);
        let details_box = row_box(&[details.upcast_ref(), copy_details.upcast_ref()]);
        copy_details.set_valign(gtk4::Align::Start);
        let details_frame =
            gtk4::Frame::new(Some(labels::label(Control::Part(Part::Details)).name));
        details_frame.set_child(Some(&details_box));

        let test = button(
            &icons,
            Some(Icon::Reload),
            &command_label(CommandId::TestConnection),
        );
        let send = button(&icons, None, &command_label(CommandId::Send));
        send.add_css_class("suggested-action");
        let cancel = button(&icons, Some(Icon::Stop), &command_label(CommandId::Cancel));
        let spacer = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        let actions_row = row_box(&[
            test.upcast_ref(),
            spacer.upcast_ref(),
            send.upcast_ref(),
            cancel.upcast_ref(),
        ]);

        let status = gtk4::Label::builder()
            .accessible_role(gtk4::AccessibleRole::Status)
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .build();
        describe(&status, Control::Part(Part::Status));
        let warning = gtk4::Button::with_label(catalog::NEW_WARNING);
        warning.set_tooltip_text(Some(catalog::NEW_WARNING_HINT));
        warning.set_visible(false);
        warning.add_css_class("flat");
        let status_bar = row_box(&[status.upcast_ref(), warning.upcast_ref()]);

        let body = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
        for side in [
            gtk4::Widget::set_margin_start,
            gtk4::Widget::set_margin_end,
            gtk4::Widget::set_margin_bottom,
            gtk4::Widget::set_margin_top,
        ] {
            side(body.upcast_ref(), 10);
        }
        body.append(&grid);
        body.append(&tabs);
        body.append(&details_frame);
        body.append(&actions_row);
        body.append(&status_bar);
        let top = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        top.append(&bar);
        top.append(&body);
        window.set_child(Some(&top));

        let w = Widgets {
            window,
            actions,
            icons,
            profiles,
            profile_names,
            host,
            port,
            sessions,
            key,
            browse,
            show_key,
            enter_key,
            fingerprint,
            tabs,
            store,
            selection,
            table,
            table_scroll,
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
            status,
            warning,
        };
        for (c, widget) in w.controls() {
            describe(widget, Control::Send(c));
        }
        w
    }

    /// The widget of each Send control that has one.
    pub fn controls(&self) -> Vec<(SendControl, &gtk4::Widget)> {
        vec![
            (SendControl::HostField, self.host.upcast_ref()),
            (SendControl::PortField, self.port.upcast_ref()),
            (SendControl::SessionsField, self.sessions.upcast_ref()),
            (SendControl::KeyField, self.key.upcast_ref()),
            (SendControl::BrowseKey, self.browse.upcast_ref()),
            (SendControl::ShowKey, self.show_key.upcast_ref()),
            (SendControl::EnterKey, self.enter_key.upcast_ref()),
            (SendControl::ProfileSwitcher, self.profiles.upcast_ref()),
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

    /// Indices of the selected rows.
    pub fn selected(&self) -> Vec<usize> {
        (0..self.store.n_items())
            .filter(|i| self.selection.is_selected(*i))
            .filter_map(|i| usize::try_from(i).ok())
            .collect()
    }
}
