//! `WinSendView`: the `SendView` and `WindowView` of `qconvoy-send`. Every
//! method renders what the controller passes and decides nothing; the
//! `WindowView` calls go to the shared frame.

use std::ops::Range;
use std::rc::{Rc, Weak};

use qconvoy_app::connection::Connection;
use qconvoy_app::enablement::{self, Enabled};
use qconvoy_app::fields::SendFields;
use qconvoy_app::keymap::CommandId;
use qconvoy_app::labels::Control;
use qconvoy_app::parts;
use qconvoy_app::prefs::Theme;
use qconvoy_app::send::change::Rows;
use qconvoy_app::send::{RowView, SendControl, change};
use qconvoy_app::tasks::CancelToken;
use qconvoy_app::view::{Ask, AskId, Request, SendView, WindowView};

use super::App;
use crate::receive::view::set_text;
use crate::sys::{Hwnd, controls, rows};

/// Removals of more rows than this free the removed rows on a worker, as
/// the AppKit view does.
const BULK_REMOVE: usize = 1000;

/// The view of the Send window.
pub struct WinSendView {
    app: Weak<App>,
}

impl WinSendView {
    /// A view over the window of `app`.
    pub fn new(app: Weak<App>) -> WinSendView {
        WinSendView { app }
    }

    fn app(&self) -> Option<Rc<App>> {
        self.app.upgrade()
    }
}

/// Frees `rows` on a worker. The start runs on a later loop turn, because
/// the controller is borrowed while it renders a removal; a refused start
/// frees them on the UI thread.
fn free_on_worker(app: &App, rows: Rows<RowView>) {
    let frame = Rc::downgrade(&app.frame);
    app.frame.defer(
        "free-rows",
        Box::new(move || {
            let Some(frame) = frame.upgrade() else { return };
            let work = Box::new(move |_: &CancelToken| drop(rows));
            frame.shell.with("free-rows", |c| c.start_view_render(work));
        }),
    );
}

impl WindowView for WinSendView {
    fn set_busy(&mut self, busy: bool) {
        if let Some(app) = self.app() {
            app.frame.set_busy(busy);
        }
    }

    fn set_status(&mut self, text: &str) {
        if let Some(app) = self.app() {
            app.frame.set_status(text);
        }
    }

    fn set_connection(&mut self, state: Connection, announce: bool) {
        if let Some(app) = self.app() {
            app.frame.set_connection(state, announce);
        }
    }

    fn set_theme(&mut self, theme: Theme) {
        if let Some(app) = self.app() {
            app.frame.set_theme(theme);
        }
    }

    fn set_zoom(&mut self, percent: u16) {
        if let Some(app) = self.app() {
            app.frame.set_zoom(percent);
        }
    }

    fn set_profiles(&mut self, names: &[String], selected: Option<usize>) {
        if let Some(app) = self.app() {
            app.frame.set_profiles(names, selected);
        }
    }

    fn set_fingerprint(&mut self, text: Option<&str>) {
        if let Some(app) = self.app() {
            app.frame.set_fingerprint(text);
        }
    }

    fn set_commands(&mut self, states: &[(CommandId, Enabled, Option<bool>)]) {
        if let Some(app) = self.app() {
            app.frame.set_commands(states);
        }
    }

    fn ask(&mut self, id: AskId, ask: Ask) {
        if let Some(app) = self.app() {
            app.frame.ask(id, ask);
        }
    }

    fn request(&mut self, request: Request) {
        if let Some(app) = self.app() {
            app.frame.request(request);
        }
    }
}

impl SendView for WinSendView {
    fn set_fields(&mut self, fields: &SendFields) {
        let Some(app) = self.app() else { return };
        let w = &app.w;
        set_text(w.host, &fields.host);
        set_text(
            w.port,
            &fields.port.map(|p| p.to_string()).unwrap_or_default(),
        );
        let at = usize::from(fields.sessions.saturating_sub(1));
        if controls::selected_item(w.sessions) != Some(at) {
            controls::select_item(w.sessions, at);
        }
        let key = fields
            .key_file
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        set_text(w.key, &key);
    }

    fn rows_inserted(&mut self, at: usize, shown: &[RowView]) {
        let Some(app) = self.app() else { return };
        let n = {
            let mut rows = app.rows.borrow_mut();
            let at = at.min(rows.len());
            rows.splice(at..at, shown.iter().cloned().map(Box::new));
            rows.len()
        };
        controls::set_count(app.w.table, n);
    }

    fn rows_removed(&mut self, ranges: &[Range<usize>]) {
        let Some(app) = self.app() else { return };
        let count: usize = ranges.iter().map(ExactSizeIterator::len).sum();
        let n = {
            let mut rows = app.rows.borrow_mut();
            if count > BULK_REMOVE {
                let gone = change::take(&mut rows, ranges);
                free_on_worker(&app, gone);
            } else {
                change::remove(&mut rows, ranges);
            }
            rows.len()
        };
        parts::mark("view-model");
        controls::set_count(app.w.table, n);
    }

    fn rows_moved(&mut self, order: &[Range<usize>]) {
        let Some(app) = self.app() else { return };
        let span = change::reorder(&mut app.rows.borrow_mut(), order);
        parts::mark("view-model");
        if !span.is_empty() {
            app.w.table.invalidate();
        }
        parts::mark("invalidate");
    }

    fn set_row(&mut self, index: usize, shown: &RowView) {
        let Some(app) = self.app() else { return };
        let changed = {
            let mut rows = app.rows.borrow_mut();
            match rows.get_mut(index) {
                Some(r) if **r != *shown => {
                    (**r).clone_from(shown);
                    true
                }
                _ => false,
            }
        };
        if changed {
            rows::redraw_row(app.w.table, index);
        }
    }

    fn set_selection(&mut self, selected: &[usize]) {
        let Some(app) = self.app() else { return };
        let table = app.w.table;
        if controls::selected_rows(table) == selected {
            return;
        }
        if !selected.is_empty() && selected.len() == app.rows.borrow().len() {
            controls::select_all_rows(table);
        } else {
            controls::select_rows(table, selected);
        }
        if let Some(first) = selected.first() {
            controls::set_focused_row(table, *first);
        }
    }

    fn set_details(&mut self, text: &str) {
        if let Some(app) = self.app() {
            set_text(app.w.details, &text.replace('\n', "\r\n"));
            controls::fit_scroll_bar(app.w.details);
        }
    }

    fn set_controls(&mut self, states: &[(SendControl, Enabled)]) {
        let Some(app) = self.app() else { return };
        let all = app.w.controls(&app.frame);
        let before = Hwnd::focused();
        for &(control, hwnd) in &all {
            let Some((_, enabled)) = states.iter().find(|(c, _)| *c == control) else {
                continue;
            };
            if hwnd.enabled() != enabled.is_ok() {
                hwnd.enable(enabled.is_ok());
            }
            app.frame.tip(hwnd, Control::Send(control), *enabled);
        }
        let takeovers: Vec<Hwnd> = all
            .iter()
            .find(|(_, h)| *h == before)
            .map(|(c, _)| enablement::takeovers(Control::Send(*c)))
            .unwrap_or_default()
            .iter()
            .filter_map(|t| all.iter().find(|(c, _)| Control::Send(*c) == *t))
            .map(|(_, h)| *h)
            .collect();
        app.frame.keep_focus(before, &takeovers);
    }
}
