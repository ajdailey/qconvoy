//! The Receive window's layout in pixels, from the font's metrics: the
//! form rows as a grid at the top, the status row and the log's buttons from
//! the bottom, the Received log between them.

use qconvoy_app::catalog;
use qconvoy_app::keymap::CommandId;
use qconvoy_app::receive::MAX_LOG;

use super::widgets::{Widgets, command_label};
use crate::frame::{Frame, FrameController};
use crate::layout::{self, Width};
use crate::sys::{Hwnd, Rect, controls};

/// The log row's buttons at the left and at the right.
type LogRow = ([(Hwnd, Width); 3], [(Hwnd, Width); 2]);

impl Widgets {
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
        let port_label_w = m.label(win, font, catalog::PORT_SEPARATOR);
        // Port and its field end at the field column's edge; the check box
        // starts the button column.
        let port_pair = [
            (port_label, Width::Fixed(port_label_w)),
            (self.port, Width::Fixed(m.text.saturating_mul(4))),
        ];
        let after_bind = [b(
            self.at_startup,
            command_label(CommandId::ReceiveAtStartup),
            true,
        )];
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
        line(
            &layout::inline(self.bind, column, &port_pair, &after_bind, m.gap),
            Some(1),
            &mut y,
        );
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
        // Groups (form, log, status) are two gaps apart.
        y = y.saturating_add(m.gap);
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
        let actions_y = status_y
            .saturating_sub(m.gap.saturating_mul(2))
            .saturating_sub(m.line);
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
        layout::fit_columns(
            self.table,
            font,
            &m,
            &[
                (catalog::COLUMN_TIME, catalog::SAMPLE_TIME),
                (catalog::COLUMN_LANDED_AS, ""),
                (catalog::COLUMN_SIZE, catalog::SAMPLE_SIZE),
                (catalog::COLUMN_FROM, catalog::SAMPLE_FROM),
            ],
            1,
        );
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

    /// The minimum client size for the layout: as wide as the wider button
    /// group, every row at its height with Receive and Stop on their own
    /// row, the log [`layout::TABLE_ROWS`] rows high.
    pub fn min_size<C: FrameController>(&self, frame: &Frame<C>) -> (i32, i32) {
        let m = frame.ui.borrow().m;
        let (left, right) = self.log_row(frame);
        let row = layout::span(&left, m.gap)
            .max(layout::span(&right, m.gap))
            .saturating_add(m.pad.saturating_mul(2));
        let (line, gap) = (m.line, m.gap);
        let h = [
            m.pad,
            line.saturating_add(gap).saturating_mul(6),
            gap,
            m.text.saturating_add(gap),
            line.saturating_mul(layout::TABLE_ROWS),
            gap,
            line,
            gap,
            line,
            gap.saturating_mul(2),
            line,
            m.pad,
        ]
        .iter()
        .fold(0i32, |a, b| a.saturating_add(*b));
        (m.text.saturating_mul(40).max(row), h)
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
