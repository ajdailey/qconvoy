//! The Receive window's controls and their layout (`layout.md`): the
//! listen address, the allow list, folders and key, the Received log with its buttons, and
//! Receive and Stop, around the frame's switcher, fingerprint and status
//! row.
//!
//! Frames are set in points from each control's alignment rectangle, the
//! part AppKit draws, so a push button's shadow margin does not count.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use objc2::Message;
use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSColor, NSControl, NSMenuItem, NSScrollView, NSTextField, NSView};
use objc2_foundation::{NSSize, NSString};
use qconvoy_app::catalog;
use qconvoy_app::keymap::{CommandId, Program, display};
use qconvoy_app::labels::{self, Control, Part};
use qconvoy_app::receive::{MAX_LOG, ReceiveControl};

use super::Controller;
use crate::frame::Frame;
use crate::icons::Icon;
use crate::sys::{self, DropField, Table};
use crate::widgets::{self, Weight, place, unit};
use crate::{menus, table};

/// The tags of the Receive controls.
pub mod tag {
    use crate::frame::PROGRAM_TAGS;
    /// Landing's Browse.
    pub const BROWSE_LANDING: isize = PROGRAM_TAGS;
    /// Staging's Browse.
    pub const BROWSE_STAGING: isize = PROGRAM_TAGS + 1;
    /// Key file's Browse.
    pub const BROWSE_KEY: isize = PROGRAM_TAGS + 2;
    /// The staging clear button.
    pub const STAGING_RESET: isize = PROGRAM_TAGS + 3;
    /// The listen address field.
    pub const BIND: isize = PROGRAM_TAGS + 4;
    /// The port field.
    pub const PORT: isize = PROGRAM_TAGS + 5;
    /// The staging field.
    pub const STAGING: isize = PROGRAM_TAGS + 6;
    /// The Allow from field.
    pub const ALLOW: isize = PROGRAM_TAGS + 7;
}

/// The Received log's columns and their samples.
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

/// One Received log row as shown.
pub struct Shown {
    /// The row's id.
    pub id: u64,
    /// Time, name, size, sender.
    pub cells: [String; 4],
}

/// The Receive controls the view renders; the shared ones are in the frame.
pub struct Widgets {
    pub bind: Retained<NSTextField>,
    pub port: Retained<NSTextField>,
    pub colon: Retained<NSTextField>,
    pub at_startup: Retained<NSButton>,
    pub allow: Retained<NSTextField>,
    /// The error beside `allow`, hidden while there is none.
    pub allow_error: Retained<NSTextField>,
    pub landing: Retained<NSTextField>,
    pub browse_landing: Retained<NSButton>,
    pub staging: Retained<NSTextField>,
    pub staging_reset: Retained<NSButton>,
    pub browse_staging: Retained<NSButton>,
    pub key: Retained<DropField>,
    pub browse_key: Retained<NSButton>,
    pub generate_key: Retained<NSButton>,
    pub export_key: Retained<NSButton>,
    pub labels: Vec<Retained<NSTextField>>,
    pub heading: Retained<NSTextField>,
    pub cap: Retained<NSTextField>,
    pub scroll: Retained<NSScrollView>,
    pub table: Retained<Table>,
    pub rows: Rc<RefCell<VecDeque<Shown>>>,
    pub context: Vec<(CommandId, Retained<NSMenuItem>)>,
    pub show_in_folder: Retained<NSButton>,
    pub copy_path: Retained<NSButton>,
    pub remove: Retained<NSButton>,
    pub no_open: Retained<NSTextField>,
    pub receive: Retained<NSButton>,
    pub stop: Retained<NSButton>,
}

fn name(c: ReceiveControl) -> &'static str {
    labels::label(Control::Receive(c)).name
}

fn command_label(id: CommandId) -> String {
    display(catalog::command(id))
}

fn command_button(
    frame: &Frame<Controller>,
    id: CommandId,
    icon: Option<Icon>,
) -> Retained<NSButton> {
    let b = widgets::button(&command_label(id), icon);
    if let Some(i) = crate::menus::command_index(Program::Receive, id) {
        sys::bind(&b, &frame.target, menus::tag(i));
    }
    b
}

fn plain_button(
    frame: &Frame<Controller>,
    text: &str,
    icon: Option<Icon>,
    tag: isize,
) -> Retained<NSButton> {
    let b = widgets::button(text, icon);
    sys::bind(&b, &frame.target, tag);
    b
}

impl Widgets {
    /// Builds the Receive controls into `frame`'s window.
    pub fn build(frame: &Rc<Frame<Controller>>) -> Widgets {
        let bind = widgets::field();
        let port = widgets::field();
        port.setPlaceholderString(Some(&NSString::from_str(name(ReceiveControl::PortField))));
        let colon = widgets::label(catalog::PORT_SEPARATOR);
        let at_startup = widgets::check(catalog::command(CommandId::ReceiveAtStartup));
        if let Some(i) = menus::command_index(Program::Receive, CommandId::ReceiveAtStartup) {
            sys::bind(&at_startup, &frame.target, menus::tag(i));
        }
        let allow = widgets::field();
        allow.setPlaceholderString(Some(&NSString::from_str(catalog::ALLOW_ANY)));
        allow.setTag(tag::ALLOW);
        let allow_error = widgets::cut_label("");
        allow_error.setTextColor(Some(&NSColor::systemRedColor()));
        allow_error.setHidden(true);
        let landing = widgets::read_only();
        let browse_landing = plain_button(
            frame,
            catalog::BROWSE,
            Some(Icon::Open),
            tag::BROWSE_LANDING,
        );
        let staging = widgets::read_only();
        let staging_reset = widgets::icon_button(Icon::Clear, catalog::STAGING_RESET_HINT);
        sys::bind(&staging_reset, &frame.target, tag::STAGING_RESET);
        let browse_staging = plain_button(
            frame,
            catalog::BROWSE,
            Some(Icon::Open),
            tag::BROWSE_STAGING,
        );
        let key = DropField::new();
        widgets::read_only_field(&key);
        let browse_key = plain_button(frame, catalog::BROWSE, Some(Icon::Open), tag::BROWSE_KEY);
        let generate_key = command_button(frame, CommandId::GenerateKey, Some(Icon::Add));
        let export_key = command_button(frame, CommandId::ExportKey, Some(Icon::Save));
        bind.setTag(tag::BIND);
        port.setTag(tag::PORT);
        staging.setTag(tag::STAGING);

        let label_texts = [
            name(ReceiveControl::ProfileSwitcher),
            name(ReceiveControl::BindField),
            name(ReceiveControl::AllowField),
            name(ReceiveControl::LandingField),
            name(ReceiveControl::StagingField),
            name(ReceiveControl::KeyField),
            labels::label(Control::Part(Part::Fingerprint)).name,
        ];
        let labels: Vec<Retained<NSTextField>> =
            label_texts.iter().map(|t| widgets::label(t)).collect();
        for (l, field) in labels.iter().zip([
            frame.profiles.as_ref() as &NSView,
            bind.as_ref(),
            allow.as_ref(),
            landing.as_ref(),
            staging.as_ref(),
            key.as_ref(),
            frame.fingerprint.as_ref(),
        ]) {
            l.setAlignment(objc2_app_kit::NSTextAlignment::Right);
            sys::title_element(field, l);
        }

        let heading = widgets::label(catalog::RECEIVED_HEADING);
        heading.setFont(Some(&widgets::font(Weight::Bold)));
        widgets::zoomed(&heading, Weight::Bold);
        let cap = widgets::label(&catalog::received_cap(MAX_LOG));
        cap.setTextColor(Some(&NSColor::secondaryLabelColor()));
        let (scroll, table) = table::new(&COLUMNS);
        table.setAllowsMultipleSelection(true);
        widgets::describe(&table, Control::Part(Part::ReceivedLog));
        let (menu, context) = menus::context(Program::Receive, &CONTEXT, &frame.target);
        sys::set_menu(&table, &menu);
        let show_in_folder = command_button(frame, CommandId::ShowInFolder, Some(Icon::Reveal));
        let copy_path = command_button(frame, CommandId::CopyPath, Some(Icon::Copy));
        let remove = command_button(frame, CommandId::RemoveFromLog, Some(Icon::Remove));
        let no_open = widgets::cut_label(catalog::NO_OPEN_HINT);
        no_open.setTextColor(Some(&NSColor::secondaryLabelColor()));
        let receive = command_button(frame, CommandId::Receive, Some(Icon::Reload));
        let stop = command_button(frame, CommandId::Stop, Some(Icon::Stop));

        let w = Widgets {
            bind,
            port,
            colon,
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
            labels,
            heading,
            cap,
            scroll,
            table,
            rows: Rc::default(),
            context,
            show_in_folder,
            copy_path,
            remove,
            no_open,
            receive,
            stop,
        };
        for v in w.views() {
            frame.content.addSubview(&v);
        }
        for (c, control) in w.controls(&frame.profiles) {
            widgets::describe(&control, Control::Receive(c));
        }
        w
    }

    fn views(&self) -> Vec<Retained<NSView>> {
        let mut out: Vec<Retained<NSView>> = self
            .labels
            .iter()
            .map(|l| Retained::into_super(Retained::into_super(l.clone())))
            .collect();
        let mut add = |v: &NSView| out.push(v.retain());
        for v in [
            self.bind.as_ref() as &NSView,
            &self.colon,
            &self.port,
            &self.at_startup,
            &self.allow,
            &self.allow_error,
            &self.landing,
            &self.browse_landing,
            &self.staging,
            &self.staging_reset,
            &self.browse_staging,
            &self.key,
            &self.browse_key,
            &self.generate_key,
            &self.export_key,
            &self.heading,
            &self.cap,
            &self.scroll,
            &self.show_in_folder,
            &self.copy_path,
            &self.remove,
            &self.no_open,
            &self.receive,
            &self.stop,
        ] {
            add(v);
        }
        out
    }

    /// The control of each Receive control id; `profiles` is the frame's
    /// switcher.
    pub fn controls(&self, profiles: &NSControl) -> Vec<(ReceiveControl, Retained<NSControl>)> {
        let c = |v: &NSControl| v.retain();
        vec![
            (ReceiveControl::BindField, c(&self.bind)),
            (ReceiveControl::PortField, c(&self.port)),
            (ReceiveControl::AllowField, c(&self.allow)),
            (ReceiveControl::LandingField, c(&self.landing)),
            (ReceiveControl::BrowseLanding, c(&self.browse_landing)),
            (ReceiveControl::StagingField, c(&self.staging)),
            (ReceiveControl::BrowseStaging, c(&self.browse_staging)),
            (ReceiveControl::KeyField, c(&self.key)),
            (ReceiveControl::BrowseKey, c(&self.browse_key)),
            (ReceiveControl::GenerateKey, c(&self.generate_key)),
            (ReceiveControl::ExportKey, c(&self.export_key)),
            (ReceiveControl::ReceiveAtStartup, c(&self.at_startup)),
            (ReceiveControl::ProfileSwitcher, c(profiles)),
            (ReceiveControl::Receive, c(&self.receive)),
            (ReceiveControl::Stop, c(&self.stop)),
            (ReceiveControl::ShowInFolder, c(&self.show_in_folder)),
            (ReceiveControl::CopyPath, c(&self.copy_path)),
            (ReceiveControl::RemoveFromLog, c(&self.remove)),
        ]
    }

    /// Ids of the selected rows.
    pub fn selected(&self) -> Vec<u64> {
        let rows = self.rows.borrow();
        table::selected(&self.table)
            .into_iter()
            .filter_map(|i| rows.get(i).map(|r| r.id))
            .collect()
    }

    /// The position of the row `id`; rows are in id order.
    pub fn position(&self, id: u64) -> Option<usize> {
        self.rows.borrow().binary_search_by_key(&id, |r| r.id).ok()
    }

    /// Lays out every control in `frame`'s content view.
    pub fn layout(&self, frame: &Frame<Controller>) {
        let u = unit();
        let size = frame.content.frame().size;
        let left = 2.0 * u;
        let right = size.width - 2.0 * u;
        let h = widgets::fit(&self.bind).height;
        let label_w = self
            .labels
            .iter()
            .map(|l| widgets::fit(l).width)
            .fold(0.0, f64::max);
        let field_x = left + label_w + u;
        let fit_w = |v: &NSView| widgets::fit(v).width;
        let trailing = [
            fit_w(&self.at_startup),
            fit_w(&self.browse_landing),
            fit_w(&self.browse_staging),
            fit_w(&self.browse_key),
            fit_w(&self.generate_key) + u + fit_w(&self.export_key),
        ]
        .into_iter()
        .fold(0.0, f64::max);
        let button_x = right - trailing;
        let field_end = button_x - u;
        let port_w = widgets::scaled(56.0);
        let colon_w = fit_w(&self.colon);
        let mut y = 2.0 * u;
        let row = |y: f64, label: &NSView| {
            let lh = widgets::fit(label).height;
            place(label, left, y + (h - lh) / 2.0, label_w, lh);
        };
        // Profile.
        row(y, &self.labels[0]);
        place(&frame.profiles, field_x, y, field_end - field_x, h);
        y += h + u;
        // Listen on: address, `:`, port at the field column's edge, then
        // Receive at Startup in the button column.
        row(y, &self.labels[1]);
        let port_x = field_end - port_w;
        let colon_x = port_x - u - colon_w;
        place(&self.bind, field_x, y, colon_x - u - field_x, h);
        let ch = widgets::fit(&self.colon).height;
        place(&self.colon, colon_x, y + (h - ch) / 2.0, colon_w, ch);
        place(&self.port, port_x, y, port_w, h);
        let ah = widgets::fit(&self.at_startup).height;
        place(
            &self.at_startup,
            button_x,
            y + (h - ah) / 2.0,
            fit_w(&self.at_startup),
            ah,
        );
        y += h + u;
        // Allow from; its error, while there is one, in the button column.
        row(y, &self.labels[2]);
        place(&self.allow, field_x, y, field_end - field_x, h);
        let eh = widgets::fit(&self.allow_error).height;
        let ew = (right - button_x).max(0.0);
        place(&self.allow_error, button_x, y + (h - eh) / 2.0, ew, eh);
        y += h + u;
        // Landing.
        row(y, &self.labels[3]);
        place(&self.landing, field_x, y, field_end - field_x, h);
        place(
            &self.browse_landing,
            button_x,
            y,
            fit_w(&self.browse_landing),
            h,
        );
        y += h + u;
        // Staging: the square clear button ends the field column.
        row(y, &self.labels[4]);
        place(&self.staging, field_x, y, field_end - h - u - field_x, h);
        place(&self.staging_reset, field_end - h, y, h, h);
        place(
            &self.browse_staging,
            button_x,
            y,
            fit_w(&self.browse_staging),
            h,
        );
        y += h + u;
        // Key file.
        row(y, &self.labels[5]);
        place(&self.key, field_x, y, field_end - field_x, h);
        place(&self.browse_key, button_x, y, fit_w(&self.browse_key), h);
        y += h + u;
        // Fingerprint, then Generate Key and Export Key.
        row(y, &self.labels[6]);
        place(&frame.fingerprint, field_x, y, field_end - field_x, h);
        let gw = fit_w(&self.generate_key);
        place(&self.generate_key, button_x, y, gw, h);
        place(
            &self.export_key,
            button_x + gw + u,
            y,
            fit_w(&self.export_key),
            h,
        );
        y += h + 2.0 * u;

        // The status row at the bottom.
        let sh = widgets::fit(&frame.status)
            .height
            .max(widgets::scaled(16.0));
        let status_y = size.height - 2.0 * u - sh;
        frame.layout_status(left, status_y, right - left);

        // The log's button rows above it: Receive and Stop at the right,
        // on a row of their own when both groups do not fit.
        let pair_w = fit_w(&self.receive).max(fit_w(&self.stop));
        let log_buttons = [&self.show_in_folder, &self.copy_path, &self.remove];
        let left_w: f64 = log_buttons.iter().map(|b| fit_w(b)).sum::<f64>() + 2.0 * u;
        let pair = 2.0 * pair_w + u;
        let wrap = left_w + u + pair > right - left;
        let mut by = status_y - 2.0 * u - h;
        let stop_x = right - pair_w;
        place(&self.stop, stop_x, by, pair_w, h);
        place(&self.receive, stop_x - u - pair_w, by, pair_w, h);
        if wrap {
            by -= h + u;
        }
        let mut x = left;
        for b in log_buttons {
            let w = fit_w(b);
            place(b, x, by, w, h);
            x += w + u;
        }
        let hint_end = if wrap { right } else { right - pair - u };
        let hint_w = hint_end - x;
        let nh = widgets::fit(&self.no_open).height;
        self.no_open.setHidden(hint_w < widgets::scaled(40.0));
        place(&self.no_open, x, by + (h - nh) / 2.0, hint_w.max(0.0), nh);

        // The heading and the table take the rest.
        let hh = widgets::fit(&self.heading).height;
        place(&self.heading, left, y, right - left, hh);
        let cw = fit_w(&self.cap);
        place(&self.cap, right - cw, y, cw, widgets::fit(&self.cap).height);
        y += hh + u;
        let table_h = (by - u - y).max(widgets::scaled(widgets::TABLE_MIN));
        place(&self.scroll, left, y, right - left, table_h);
        table::fit_columns(&self.table, &COLUMNS, 1, self.scroll.contentSize().width);

        let fields_w = widgets::scaled(160.0).max(widgets::field_width(
            &frame.fingerprint,
            catalog::SAMPLE_FINGERPRINT,
        ));
        let min_w = 4.0 * u + label_w + u + fields_w + u + trailing;
        let min_h =
            y + widgets::scaled(widgets::TABLE_MIN) + u + 2.0 * (h + u) + 2.0 * u + sh + 2.0 * u;
        frame
            .window
            .setContentMinSize(NSSize::new(min_w.ceil(), min_h.ceil()));
    }
}
