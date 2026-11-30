//! The Receive window's controls, their order and their layout.

use qconvoy_app::catalog;
use qconvoy_app::keymap::CommandId;
use qconvoy_app::labels::{self, Control, Part};
use qconvoy_app::receive::{MAX_LOG, ReceiveControl};

use crate::frame::{Frame, FrameController};
use crate::icons::Icon;
use crate::layout::{self, Width};
use crate::sys::controls::{self, Column, Kind};
use crate::sys::{Hwnd, Rect};
use crate::sys::{theme, window};

/// Every Receive control.
#[allow(missing_docs, reason = "each field is its control")]
pub struct Widgets {
    pub labels: Vec<(Hwnd, &'static str)>,
    pub bind: Hwnd,
    pub port: Hwnd,
    pub at_startup: Hwnd,
    pub landing: Hwnd,
    pub browse_landing: Hwnd,
    pub staging: Hwnd,
    pub browse_staging: Hwnd,
    pub staging_reset: Hwnd,
    pub key: Hwnd,
    pub browse_key: Hwnd,
    pub generate_key: Hwnd,
    pub export_key: Hwnd,
    pub heading: Hwnd,
    pub cap: Hwnd,
    pub table: Hwnd,
    pub show_in_folder: Hwnd,
    pub copy_path: Hwnd,
    pub remove: Hwnd,
    pub no_open: Hwnd,
    pub receive: Hwnd,
    pub stop: Hwnd,
}

/// The log row's buttons at the left and at the right.
type LogRow = ([(Hwnd, Width); 3], [(Hwnd, Width); 2]);

/// The Received log's context menu.
pub const CONTEXT: [CommandId; 3] = [
    CommandId::ShowInFolder,
    CommandId::CopyPath,
    CommandId::RemoveFromLog,
];

fn name(c: ReceiveControl) -> &'static str {
    labels::label(Control::Receive(c)).name
}

fn command_label(id: CommandId) -> &'static str {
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
            let l = frame.add(Kind::Label, id, text);
            labels.push((l, text));
            l
        };
        let l_profile = label(frame, name(ReceiveControl::ProfileSwitcher), next());
        let l_bind = label(frame, name(ReceiveControl::BindField), next());
        let bind = frame.add(Kind::Edit, next(), "");
        let l_port = label(frame, name(ReceiveControl::PortField), next());
        let port = frame.add(Kind::Edit, next(), "");
        controls::limit(port, 5);
        let at_startup = frame.add(
            Kind::Check,
            next(),
            command_label(CommandId::ReceiveAtStartup),
        );
        let l_landing = label(frame, name(ReceiveControl::LandingField), next());
        let landing = frame.add(Kind::ReadOnly, next(), "");
        let browse_landing = frame.add(Kind::Button, next(), catalog::BROWSE);
        let l_staging = label(frame, name(ReceiveControl::StagingField), next());
        let staging = frame.add(Kind::ReadOnly, next(), "");
        let browse_staging = frame.add(Kind::Button, next(), catalog::BROWSE);
        let staging_reset = frame.add(Kind::IconButton, next(), catalog::STAGING_RESET_HINT);
        let l_key = label(frame, name(ReceiveControl::KeyField), next());
        let key = frame.add(Kind::ReadOnly, next(), "");
        let browse_key = frame.add(Kind::Button, next(), catalog::BROWSE);
        let generate_key = frame.add(Kind::Button, next(), command_label(CommandId::GenerateKey));
        let export_key = frame.add(Kind::Button, next(), command_label(CommandId::ExportKey));
        let l_fp = label(
            frame,
            labels::label(Control::Part(Part::Fingerprint)).name,
            next(),
        );
        let heading = frame.add(Kind::Label, next(), catalog::RECEIVED_HEADING);
        let cap = frame.add(Kind::Text, next(), &catalog::received_cap(MAX_LOG));
        let table = frame.add(
            Kind::Table,
            next(),
            labels::label(Control::Part(Part::ReceivedLog)).name,
        );
        let show_in_folder =
            frame.add(Kind::Button, next(), command_label(CommandId::ShowInFolder));
        let copy_path = frame.add(Kind::Button, next(), command_label(CommandId::CopyPath));
        let remove = frame.add(
            Kind::Button,
            next(),
            command_label(CommandId::RemoveFromLog),
        );
        let no_open = frame.add(Kind::Text, next(), catalog::NO_OPEN_HINT);
        let receive = frame.add(Kind::Button, next(), command_label(CommandId::Receive));
        let stop = frame.add(Kind::Button, next(), command_label(CommandId::Stop));
        let w = Widgets {
            labels,
            bind,
            port,
            at_startup,
            landing,
            browse_landing,
            staging,
            browse_staging,
            staging_reset,
            key,
            browse_key,
            generate_key,
            export_key,
            heading,
            cap,
            table,
            show_in_folder,
            copy_path,
            remove,
            no_open,
            receive,
            stop,
        };
        window::order(&[
            l_profile,
            frame.profiles,
            l_bind,
            bind,
            l_port,
            port,
            at_startup,
            l_landing,
            landing,
            browse_landing,
            l_staging,
            staging,
            staging_reset,
            browse_staging,
            l_key,
            key,
            browse_key,
            l_fp,
            frame.fingerprint,
            generate_key,
            export_key,
            // The heading right before the log names it.
            cap,
            heading,
            table,
            show_in_folder,
            copy_path,
            remove,
            no_open,
            receive,
            stop,
            frame.status,
            frame.warning,
        ]);
        w.set_columns(frame);
        w.set_icons(frame);
        for (c, hwnd) in w.controls(frame) {
            frame.tip(hwnd, Control::Receive(c), Ok(()));
        }
        frame.tips.set(staging_reset, catalog::STAGING_RESET_HINT);
        frame.tip(table, Control::Part(Part::ReceivedLog), Ok(()));
        frame.tips.set(no_open, catalog::NO_OPEN_HINT);
        for (b, c) in [
            (browse_landing, ReceiveControl::BrowseLanding),
            (browse_staging, ReceiveControl::BrowseStaging),
            (browse_key, ReceiveControl::BrowseKey),
        ] {
            theme::set_accessible_name(b, name(c));
        }
        theme::set_accessible_name(table, labels::label(Control::Part(Part::ReceivedLog)).name);
        w
    }

    /// Every control with a `ReceiveControl` state.
    pub fn controls<C: FrameController>(&self, frame: &Frame<C>) -> Vec<(ReceiveControl, Hwnd)> {
        vec![
            (ReceiveControl::BindField, self.bind),
            (ReceiveControl::PortField, self.port),
            (ReceiveControl::LandingField, self.landing),
            (ReceiveControl::BrowseLanding, self.browse_landing),
            (ReceiveControl::StagingField, self.staging),
            (ReceiveControl::BrowseStaging, self.browse_staging),
            (ReceiveControl::KeyField, self.key),
            (ReceiveControl::BrowseKey, self.browse_key),
            (ReceiveControl::GenerateKey, self.generate_key),
            (ReceiveControl::ExportKey, self.export_key),
            (ReceiveControl::ReceiveAtStartup, self.at_startup),
            (ReceiveControl::ProfileSwitcher, frame.profiles),
            (ReceiveControl::Receive, self.receive),
            (ReceiveControl::Stop, self.stop),
            (ReceiveControl::ShowInFolder, self.show_in_folder),
            (ReceiveControl::CopyPath, self.copy_path),
            (ReceiveControl::RemoveFromLog, self.remove),
        ]
    }

    /// The buttons with an icon, and the icon.
    pub fn icon_buttons(&self) -> [(Hwnd, Icon); 9] {
        [
            (self.browse_landing, Icon::Open),
            (self.browse_staging, Icon::Open),
            (self.staging_reset, Icon::Clear),
            (self.browse_key, Icon::Open),
            (self.generate_key, Icon::Add),
            (self.export_key, Icon::Save),
            (self.show_in_folder, Icon::Reveal),
            (self.copy_path, Icon::Copy),
            (self.remove, Icon::Remove),
        ]
    }

    /// Sets each button's icon from the frame's current set.
    pub fn set_icons<C: FrameController>(&self, frame: &Frame<C>) {
        let icons = frame.current.icons();
        for (b, icon) in self.icon_buttons() {
            icons.with_button(icon, |i| controls::set_button_icon(b, i));
        }
        icons.with_button(Icon::Reload, |i| controls::set_button_icon(self.receive, i));
        icons.with_button(Icon::Stop, |i| controls::set_button_icon(self.stop, i));
    }

    fn set_columns<C: FrameController>(&self, frame: &Frame<C>) {
        let t = frame.ui.borrow().m.text;
        controls::set_columns(
            self.table,
            &[
                Column {
                    title: catalog::COLUMN_TIME,
                    width: t.saturating_mul(9),
                },
                Column {
                    title: catalog::COLUMN_LANDED_AS,
                    width: t.saturating_mul(16),
                },
                Column {
                    title: catalog::COLUMN_SIZE,
                    width: t.saturating_mul(5),
                },
                Column {
                    title: catalog::COLUMN_FROM,
                    width: t.saturating_mul(10),
                },
            ],
        );
    }

    /// Lays the window out in its `w` by `h` client area.
    pub fn layout<C: FrameController>(&self, frame: &Frame<C>, w: i32, h: i32) {
        let ui = frame.ui.borrow();
        let (m, font) = (ui.m, &ui.font);
        let win = frame.window;
        let label_w = self
            .labels
            .iter()
            .map(|(_, t)| m.label(win, font, t))
            .max()
            .unwrap_or(0);
        let browse = m.button(win, font, catalog::BROWSE, true);
        let x = m.pad;
        let inner = w.saturating_sub(m.pad.saturating_mul(2));
        let field_x = x.saturating_add(label_w).saturating_add(m.gap);
        let field_w = inner.saturating_sub(label_w).saturating_sub(m.gap);
        let mut y = m.pad;
        let line = |items: &[(Hwnd, Width)], label: Option<usize>, y: &mut i32| {
            if let Some((l, _)) = label.and_then(|i| self.labels.get(i)) {
                layout::label(*l, x, *y, label_w, &m);
            }
            layout::row(items, field_x, *y, field_w, m.line, m.gap);
            *y = y.saturating_add(m.line).saturating_add(m.gap);
        };
        let b = |hwnd: Hwnd, text: &str, icon: bool| {
            (hwnd, Width::Fixed(m.button(win, font, text, icon)))
        };
        // As a grid: every field ends at one column edge, and each row's
        // buttons start there, so the Browse buttons line up.
        let port_label = self.labels.get(2).map_or(Hwnd::NONE, |l| l.0);
        let port_label_w = m.label(win, font, name(ReceiveControl::PortField));
        let after_bind = [
            (port_label, Width::Fixed(port_label_w)),
            (self.port, Width::Fixed(m.text.saturating_mul(4))),
            b(
                self.at_startup,
                command_label(CommandId::ReceiveAtStartup),
                true,
            ),
        ];
        // Generate Key and Export Key follow the fingerprint, which they
        // change, so the key row's Browse stays in the Browse column.
        let after_fingerprint = [
            b(
                self.generate_key,
                command_label(CommandId::GenerateKey),
                true,
            ),
            b(self.export_key, command_label(CommandId::ExportKey), true),
        ];
        let right = layout::span(&after_bind, m.gap)
            .max(layout::span(&after_fingerprint, m.gap))
            .max(browse);
        let column = field_w
            .saturating_sub(right)
            .saturating_sub(m.gap)
            .max(m.line);
        let with = |field: Hwnd, after: &[(Hwnd, Width)]| {
            let mut items = vec![(field, Width::Fixed(column))];
            items.extend_from_slice(after);
            items.push((Hwnd::NONE, Width::Fill));
            items
        };
        line(&with(frame.profiles, &[]), Some(0), &mut y);
        line(&with(self.bind, &after_bind), Some(1), &mut y);
        // The port label sits in the row, centered like the others.
        let r = port_label.rect_in(win);
        layout::label(port_label, r.x, r.y, r.w, &m);
        let browse_at = |hwnd: Hwnd| [(hwnd, Width::Fixed(browse))];
        line(
            &with(self.landing, &browse_at(self.browse_landing)),
            Some(3),
            &mut y,
        );
        // The reset button ends the field's column, so Browse stays in line.
        line(
            &[
                (
                    self.staging,
                    Width::Fixed(column.saturating_sub(m.line).saturating_sub(m.gap)),
                ),
                (self.staging_reset, Width::Fixed(m.line)),
                (self.browse_staging, Width::Fixed(browse)),
                (Hwnd::NONE, Width::Fill),
            ],
            Some(4),
            &mut y,
        );
        line(
            &with(self.key, &browse_at(self.browse_key)),
            Some(5),
            &mut y,
        );
        line(
            &with(frame.fingerprint, &after_fingerprint),
            Some(6),
            &mut y,
        );
        controls::set_combo_height(frame.profiles, m.line);
        let cap_w = m.label(win, font, &catalog::received_cap(MAX_LOG));
        layout::row(
            &[(self.heading, Width::Fill), (self.cap, Width::Fixed(cap_w))],
            x,
            y,
            inner,
            m.text.saturating_add(4),
            m.gap,
        );
        y = y.saturating_add(m.text).saturating_add(m.gap);
        let status_h = m.line;
        let bottom = h.saturating_sub(m.pad);
        let status_y = bottom.saturating_sub(status_h);
        // One row: the log buttons at the left, Receive and Stop at the
        // right, the hint between them where it fits. Narrower than both
        // groups (150 % zoom on a 1024 px screen), Receive and Stop take
        // their own row below, so neither is cut off.
        let (left, right) = self.log_row(frame);
        let groups = layout::span(&left, m.gap)
            .saturating_add(layout::span(&right, m.gap))
            .saturating_add(m.gap);
        let one_row = inner >= groups;
        let actions_y = status_y.saturating_sub(m.gap).saturating_sub(m.line);
        let buttons_y = if one_row {
            actions_y
        } else {
            actions_y.saturating_sub(m.gap).saturating_sub(m.line)
        };
        let table_h = buttons_y
            .saturating_sub(m.gap)
            .saturating_sub(y)
            .max(m.line);
        self.table.place(Rect {
            x,
            y,
            w: inner,
            h: table_h,
        });
        let hint_fits = one_row
            && inner.saturating_sub(groups).saturating_sub(m.gap)
                >= m.label(win, font, catalog::NO_OPEN_HINT);
        self.no_open.show(hint_fits);
        let mut items = left.to_vec();
        items.push((
            if hint_fits { self.no_open } else { Hwnd::NONE },
            Width::Fill,
        ));
        if one_row {
            items.extend_from_slice(&right);
        } else {
            let mut actions = vec![(Hwnd::NONE, Width::Fill)];
            actions.extend_from_slice(&right);
            layout::row(&actions, x, actions_y, inner, m.line, m.gap);
        }
        layout::row(&items, x, buttons_y, inner, m.line, m.gap);
        if hint_fits {
            let r = self.no_open.rect_in(win);
            layout::label(self.no_open, r.x, r.y, r.w, &m);
        }
        let warn_w = m.button(win, font, catalog::NEW_WARNING, false);
        layout::row(
            &[
                (frame.status, Width::Fill),
                (frame.warning, Width::Fixed(warn_w)),
            ],
            x,
            status_y,
            inner,
            status_h,
            m.gap,
        );
        let dy = (m.line.saturating_sub(m.text)) / 2;
        let r = frame.status.rect_in(win);
        frame.status.place(Rect {
            y: r.y.saturating_add(dy),
            h: m.text.saturating_add(2),
            ..r
        });
        frame.tips.moved_all();
    }

    /// The minimum client size for the layout.
    pub fn min_size<C: FrameController>(&self, frame: &Frame<C>) -> (i32, i32) {
        let m = frame.ui.borrow().m;
        let (left, right) = self.log_row(frame);
        let row = layout::span(&left, m.gap)
            .max(layout::span(&right, m.gap))
            .saturating_add(m.pad.saturating_mul(2));
        (
            m.text.saturating_mul(40).max(row),
            m.line.saturating_mul(16),
        )
    }

    /// The log row's buttons: Show in Folder, Copy Path and Remove from Log
    /// at the left; Receive and Stop, one width, at the right.
    fn log_row<C: FrameController>(&self, frame: &Frame<C>) -> LogRow {
        let ui = frame.ui.borrow();
        let (m, font, win) = (ui.m, &ui.font, frame.window);
        let b = |hwnd: Hwnd, id: CommandId| {
            (
                hwnd,
                Width::Fixed(m.button(win, font, command_label(id), true)),
            )
        };
        let pair = m
            .button(win, font, command_label(CommandId::Receive), true)
            .max(m.button(win, font, command_label(CommandId::Stop), true));
        (
            [
                b(self.show_in_folder, CommandId::ShowInFolder),
                b(self.copy_path, CommandId::CopyPath),
                b(self.remove, CommandId::RemoveFromLog),
            ],
            [
                (self.receive, Width::Fixed(pair)),
                (self.stop, Width::Fixed(pair)),
            ],
        )
    }
}
