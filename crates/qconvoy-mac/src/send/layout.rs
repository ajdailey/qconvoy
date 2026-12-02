//! The Send window's layout (`layout.md` "Layout rules"): the form at the
//! top, the status row, the action row and Details from the bottom, the
//! tabs taking the rest. Frames are set in points on each control's
//! alignment rectangle, as on Receive.

use objc2_app_kit::NSView;
use objc2_foundation::NSSize;
use qconvoy_app::catalog;

use super::Controller;
use super::widgets::{COLUMNS, Widgets};
use crate::frame::Frame;
use crate::table;
use crate::widgets::{self, place, unit};

/// The width of the port field and the Sessions drop-down at 100 % zoom.
const NARROW: f64 = 56.0;
/// The height of the Details text at 100 % zoom: four lines.
const DETAILS: f64 = 68.0;
/// The least width of a field at 100 % zoom.
const FIELD_MIN: f64 = 160.0;

fn fit_w(v: &NSView) -> f64 {
    widgets::fit(v).width
}

impl Widgets {
    /// Lays out every control in `frame`'s content view.
    pub fn layout(&self, frame: &Frame<Controller>) {
        let u = unit();
        let size = frame.content.frame().size;
        let left = 2.0 * u;
        let right = size.width - 2.0 * u;
        let h = widgets::fit(&self.host).height;
        let label_w = self.labels.iter().map(|l| fit_w(l)).fold(0.0, f64::max);
        let field_x = left + label_w + u;
        let after_fingerprint = fit_w(&self.show_key) + u + fit_w(&self.enter_key);
        let trailing = fit_w(&self.browse).max(after_fingerprint);
        let button_x = right - trailing;
        let field_end = button_x - u;
        let narrow = widgets::scaled(NARROW);
        let label = |y: f64, v: &NSView, x: f64, w: f64| {
            let lh = widgets::fit(v).height;
            place(v, x, y + (h - lh) / 2.0, w, lh);
        };
        let mut y = 2.0 * u;
        // Profile.
        label(y, &self.labels[0], left, label_w);
        place(&frame.profiles, field_x, y, field_end - field_x, h);
        y += h + u;
        // Receiver: host, `:`, the port ending at the field column's edge.
        label(y, &self.labels[1], left, label_w);
        let port_x = field_end - narrow;
        let colon_w = fit_w(&self.colon);
        let colon_x = port_x - u - colon_w;
        place(&self.host, field_x, y, colon_x - u - field_x, h);
        label(y, &self.colon, colon_x, colon_w);
        place(&self.port, port_x, y, narrow, h);
        y += h + u;
        // Key file and its Browse.
        label(y, &self.labels[2], left, label_w);
        place(&self.key, field_x, y, field_end - field_x, h);
        place(&self.browse, button_x, y, fit_w(&self.browse), h);
        y += h + u;
        // Fingerprint, Sessions at the field column's edge, then Show Key
        // and Enter Key in the button column.
        label(y, &self.labels[3], left, label_w);
        let sessions_x = field_end - narrow;
        let sl_w = fit_w(&self.sessions_label);
        let sl_x = sessions_x - u - sl_w;
        place(&frame.fingerprint, field_x, y, sl_x - u - field_x, h);
        label(y, &self.sessions_label, sl_x, sl_w);
        place(&self.sessions, sessions_x, y, narrow, h);
        let sw = fit_w(&self.show_key);
        place(&self.show_key, button_x, y, sw, h);
        place(
            &self.enter_key,
            button_x + sw + u,
            y,
            fit_w(&self.enter_key),
            h,
        );
        y += h + 2.0 * u;

        // From the bottom: the status row, the action row, Details.
        let sh = widgets::fit(&frame.status)
            .height
            .max(widgets::scaled(16.0));
        let status_y = size.height - 2.0 * u - sh;
        frame.layout_status(left, status_y, right - left);
        let actions_y = status_y - 2.0 * u - h;
        place(&self.test, left, actions_y, fit_w(&self.test), h);
        let pair_w = fit_w(&self.send).max(fit_w(&self.cancel));
        place(&self.cancel, right - pair_w, actions_y, pair_w, h);
        place(&self.send, right - 2.0 * pair_w - u, actions_y, pair_w, h);
        let details_h = widgets::scaled(DETAILS);
        let details_y = actions_y - 2.0 * u - details_h;
        let copy_w = fit_w(&self.copy_details);
        place(&self.copy_details, right - copy_w, details_y, copy_w, h);
        place(
            &self.details_scroll,
            left,
            details_y,
            right - copy_w - u - left,
            details_h,
        );
        let dh = widgets::fit(&self.details_label).height;
        let dl_y = details_y - u - dh;
        place(&self.details_label, left, dl_y, right - left, dh);

        // The tabs take the rest.
        let tabs_h = (dl_y - 2.0 * u - y).max(self.tabs_min());
        place(&self.tabs, left, y, right - left, tabs_h);
        let inner = self.tabs.contentRect().size;
        for p in [&self.files_page, &self.text_page] {
            if p.frame().size != inner {
                p.setFrameSize(inner);
            }
        }

        let fingerprint_row = widgets::field_width(&frame.fingerprint, catalog::SAMPLE_FINGERPRINT)
            + u
            + fit_w(&self.sessions_label)
            + u
            + narrow;
        let fields_w = widgets::scaled(FIELD_MIN).max(fingerprint_row);
        let min_w = [
            4.0 * u + label_w + u + fields_w + u + trailing,
            4.0 * u + self.page_buttons_w() + 2.0 * u,
            4.0 * u + fit_w(&self.test) + 3.0 * u + 2.0 * pair_w,
        ]
        .into_iter()
        .fold(0.0, f64::max);
        let min_h = y
            + self.tabs_min()
            + 2.0 * u
            + dh
            + u
            + details_h
            + 2.0 * u
            + h
            + 2.0 * u
            + sh
            + 2.0 * u;
        frame
            .window
            .setContentMinSize(NSSize::new(min_w.ceil(), min_h.ceil()));
    }

    fn page_buttons_w(&self) -> f64 {
        let u = unit();
        [
            &self.add_files,
            &self.add_folder,
            &self.remove,
            &self.delete,
        ]
        .iter()
        .map(|b| fit_w(b) + u)
        .sum()
    }

    /// The least height of the tabs: their chrome (the tab row and the
    /// border around the page), the page's margins, the table's least
    /// height and the button row.
    fn tabs_min(&self) -> f64 {
        let u = unit();
        let h = widgets::fit(&self.add_files).height;
        let content = self.tabs.contentRect().size.height;
        let height = widgets::frame(&self.tabs).3;
        let chrome = if content > 0.0 && height > content {
            height - content
        } else {
            self.tabs.minimumSize().height
        };
        chrome + 3.0 * u + widgets::scaled(widgets::TABLE_MIN) + h
    }

    /// Lays out the Files page in its `size`: the table, then its buttons
    /// and the drop hint.
    pub fn layout_files(&self, size: NSSize) {
        let u = unit();
        let (left, right) = (u, size.width - u);
        let h = widgets::fit(&self.add_files).height;
        let by = size.height - u - h;
        let mut x = left;
        for b in [
            &self.add_files,
            &self.add_folder,
            &self.remove,
            &self.delete,
        ] {
            let w = fit_w(b);
            place(b, x, by, w, h);
            x += w + u;
        }
        let hint_w = right - x;
        let nh = widgets::fit(&self.hint).height;
        self.hint.setHidden(hint_w < widgets::scaled(40.0));
        place(&self.hint, x, by + (h - nh) / 2.0, hint_w.max(0.0), nh);
        let table_h = (by - u - u).max(widgets::scaled(widgets::TABLE_MIN));
        place(&self.scroll, left, u, right - left, table_h);
        table::fit_columns(&self.table, &COLUMNS, 0, self.scroll.contentSize().width);
    }

    /// Lays out the Text page in its `size`: the text, then Queue Text.
    pub fn layout_text(&self, size: NSSize) {
        let u = unit();
        let (left, right) = (u, size.width - u);
        let h = widgets::fit(&self.queue_text).height;
        let by = size.height - u - h;
        place(&self.queue_text, left, by, fit_w(&self.queue_text), h);
        place(
            &self.text_scroll,
            left,
            u,
            right - left,
            (by - 2.0 * u).max(h),
        );
    }
}
