//! The Send window's layout in pixels, from the font's metrics: fields at
//! the top, status, actions and Details from the bottom, the tab page
//! between them.

use qconvoy_app::catalog;
use qconvoy_app::keymap::CommandId;

use super::widgets::{FINGERPRINT, HOST, KEY, PORT, PROFILE, SESSIONS, Widgets, command_label};
use crate::frame::{Frame, FrameController};
use crate::layout::{self, Width};
use crate::sys::{Hwnd, Rect, controls, rows};

impl Widgets {
    /// Lays the window out in its `w` by `h` client area.
    pub fn layout<C: FrameController>(&self, frame: &Frame<C>, w: i32, h: i32) {
        let ui = frame.ui.borrow();
        let (m, font) = (ui.m, &ui.font);
        let win = frame.window;
        let left = [PROFILE, HOST, KEY, FINGERPRINT];
        let label_w = left
            .iter()
            .filter_map(|i| self.labels.get(*i))
            .map(|(_, t)| m.label(win, font, t))
            .max()
            .unwrap_or(0);
        let x = m.pad;
        let inner = w.saturating_sub(m.pad.saturating_mul(2));
        let field_x = x.saturating_add(label_w).saturating_add(m.gap);
        let field_w = inner.saturating_sub(label_w).saturating_sub(m.gap);
        let mut y = m.pad;
        let label_at = |i: usize| self.labels.get(i).map_or(Hwnd::NONE, |l| l.0);
        let inline = |i: usize| {
            let text = self.labels.get(i).map_or("", |l| l.1);
            (label_at(i), Width::Fixed(m.label(win, font, text)))
        };
        let line = |items: &[(Hwnd, Width)], label: usize, y: &mut i32| {
            layout::label(label_at(label), x, *y, label_w, &m);
            let placed = layout::row(items, field_x, *y, field_w, m.line, m.gap);
            // An inline label sits centered in the row, like the left ones.
            for ((hwnd, _), r) in items.iter().zip(placed) {
                if self.labels.iter().any(|(l, _)| l == hwnd) {
                    layout::label(*hwnd, r.x, r.y, r.w, &m);
                }
            }
            *y = y.saturating_add(m.line).saturating_add(m.gap);
        };
        let b = |hwnd: Hwnd, text: &str, icon: bool| {
            (hwnd, Width::Fixed(m.button(win, font, text, icon)))
        };
        let narrow = Width::Fixed(m.text.saturating_mul(4));
        // As a grid: every field ends at one column edge, and each row's
        // controls start there.
        // An inline label and its field end at the field column's edge.
        let port_pair = [inline(PORT), (self.port, narrow)];
        let after_key = [b(self.browse, catalog::BROWSE, true)];
        // Show Key and Enter Key follow the fingerprint, as Generate Key and
        // Export Key do on Receive, so Browse stays alone in its column.
        let after_fingerprint = [
            b(self.show_key, command_label(CommandId::ShowKey), true),
            b(self.enter_key, command_label(CommandId::EnterKey), true),
        ];
        let sessions_pair = [inline(SESSIONS), (self.sessions, narrow)];
        let right = layout::span(&after_key, m.gap).max(layout::span(&after_fingerprint, m.gap));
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
        line(&with(frame.profiles, &[]), PROFILE, &mut y);
        line(
            &layout::inline(self.host, column, &port_pair, &[], m.gap),
            HOST,
            &mut y,
        );
        line(&with(self.key, &after_key), KEY, &mut y);
        line(
            &layout::inline(
                frame.fingerprint,
                column,
                &sessions_pair,
                &after_fingerprint,
                m.gap,
            ),
            FINGERPRINT,
            &mut y,
        );
        controls::set_combo_height(frame.profiles, m.line);
        controls::set_combo_height(self.sessions, m.line);

        // From the bottom: status, actions, Details.
        let bottom = h.saturating_sub(m.pad);
        let status_y = bottom.saturating_sub(m.line);
        // Groups (form, tabs, Details, actions, status) are two gaps apart.
        let group = m.gap.saturating_mul(2);
        let actions_y = status_y.saturating_sub(group).saturating_sub(m.line);
        let details_h = m.text.saturating_mul(4);
        let details_y = actions_y.saturating_sub(group).saturating_sub(details_h);
        let details_label_y = details_y.saturating_sub(m.text).saturating_sub(4);

        y = y.saturating_add(m.gap);
        let tab_h = rows::tab_height(self.tabs).max(m.line);
        self.tabs.place(Rect {
            x,
            y,
            w: inner,
            h: tab_h,
        });
        y = y.saturating_add(tab_h).saturating_add(m.gap / 2);
        let page_buttons_y = details_label_y.saturating_sub(group).saturating_sub(m.line);
        let page_h = page_buttons_y
            .saturating_sub(m.gap)
            .saturating_sub(y)
            .max(m.line);
        self.table.place(Rect {
            x,
            y,
            w: inner,
            h: page_h,
        });
        layout::fit_columns(
            self.table,
            font,
            &m,
            &[
                (catalog::COLUMN_NAME, ""),
                (catalog::COLUMN_SIZE, catalog::SAMPLE_SIZE),
                (catalog::COLUMN_STATUS, catalog::SAMPLE_STATUS),
                (catalog::COLUMN_PROGRESS, catalog::SAMPLE_PROGRESS),
            ],
            0,
        );
        layout::row(
            &[
                b(self.add_files, command_label(CommandId::AddFiles), true),
                b(self.add_folder, command_label(CommandId::AddFolder), true),
                b(self.remove, command_label(CommandId::RemoveSelected), true),
                b(self.delete, command_label(CommandId::DeleteRows), true),
                (self.hint, Width::Fill),
            ],
            x,
            page_buttons_y,
            inner,
            m.line,
            m.gap,
        );
        let hint = self.hint.rect_in(win);
        self.hint.place(Rect {
            y: hint.y.saturating_add((m.line.saturating_sub(m.text)) / 2),
            h: m.text.saturating_add(2),
            ..hint
        });
        let text_y = y.saturating_add(m.text).saturating_add(4);
        self.text_label.place(Rect {
            x,
            y,
            w: inner,
            h: m.text.saturating_add(2),
        });
        self.text.place(Rect {
            x,
            y: text_y,
            w: inner,
            h: page_h.saturating_sub(m.text).saturating_sub(4).max(m.line),
        });
        layout::row(
            &[b(
                self.queue_text,
                command_label(CommandId::QueueText),
                true,
            )],
            x,
            page_buttons_y,
            inner,
            m.line,
            m.gap,
        );

        self.details_label.place(Rect {
            x,
            y: details_label_y,
            w: inner,
            h: m.text.saturating_add(2),
        });
        layout::row(
            &[
                (self.details, Width::Fill),
                b(self.copy_details, catalog::COPY, true),
            ],
            x,
            details_y,
            inner,
            details_h,
            m.gap,
        );
        controls::fit_scroll_bar(self.details);
        // Send and Cancel are one width, as Receive and Stop.
        let pair = Width::Fixed(
            m.button(win, font, command_label(CommandId::Send), true)
                .max(m.button(win, font, command_label(CommandId::Cancel), true)),
        );
        let copy = self.copy_details.rect_in(win);
        self.copy_details.place(Rect { h: m.line, ..copy });
        layout::row(
            &[
                b(self.test, command_label(CommandId::TestConnection), true),
                (Hwnd::NONE, Width::Fill),
                (self.send, pair),
                (self.cancel, pair),
            ],
            x,
            actions_y,
            inner,
            m.line,
            m.gap,
        );
        let warn_w = m.button(win, font, catalog::NEW_WARNING, false);
        layout::row(
            &[
                (frame.status, Width::Fill),
                (frame.warning, Width::Fixed(warn_w)),
            ],
            x,
            status_y,
            inner,
            m.line,
            m.gap,
        );
        let r = frame.status.rect_in(win);
        frame.status.place(Rect {
            y: r.y.saturating_add((m.line.saturating_sub(m.text)) / 2),
            h: m.text.saturating_add(2),
            ..r
        });
        frame.tips.moved_all();
    }

    /// The minimum client size for the layout: every row at its height,
    /// the table [`layout::TABLE_ROWS`] rows high.
    pub fn min_size<C: FrameController>(&self, frame: &Frame<C>) -> (i32, i32) {
        let m = frame.ui.borrow().m;
        let (line, gap) = (m.line, m.gap);
        let row = line.saturating_add(gap);
        let group = gap.saturating_mul(2);
        let h = [
            m.pad,
            row.saturating_mul(4),
            gap,
            rows::tab_height(self.tabs).max(line),
            gap / 2,
            line.saturating_mul(layout::TABLE_ROWS),
            group,
            line,
            group,
            m.text.saturating_add(4),
            m.text.saturating_mul(4),
            group,
            line,
            group,
            line,
            m.pad,
        ]
        .iter()
        .fold(0i32, |a, b| a.saturating_add(*b));
        (m.text.saturating_mul(44), h)
    }
}
