//! `GtkSendView`: the `SendView` and `WindowView` of `qconvoy-send`. Every
//! method renders what the controller passes and decides nothing; the
//! `WindowView` calls go to the shared frame.

use std::rc::{Rc, Weak};

use gtk4::prelude::*;
use qconvoy_app::enablement::Enabled;
use qconvoy_app::fields::SendFields;
use qconvoy_app::keymap::{CommandId, Program};
use qconvoy_app::labels::Control;
use qconvoy_app::prefs::Theme;
use qconvoy_app::send::{RowView, SendControl};
use qconvoy_app::view::{Ask, AskId, Request, SendView, WindowView};

use super::App;
use super::row::RowObject;
use crate::widgets::set_text;

/// The view of the Send window.
pub struct GtkSendView {
    app: Weak<App>,
}

impl GtkSendView {
    /// A view over the window of `app`.
    pub fn new(app: Weak<App>) -> GtkSendView {
        GtkSendView { app }
    }

    fn app(&self) -> Option<Rc<App>> {
        self.app.upgrade()
    }
}

impl WindowView for GtkSendView {
    fn set_busy(&mut self, busy: bool) {
        if let Some(app) = self.app() {
            app.frame.set_busy(busy);
        }
    }

    fn set_status(&mut self, text: &str) {
        if let Some(app) = self.app() {
            app.frame.status.set_text(text);
        }
    }

    fn set_theme(&mut self, theme: Theme) {
        if let Some(app) = self.app() {
            app.frame.set_theme(theme);
        }
    }

    fn set_zoom(&mut self, percent: u16) {
        if let Some(app) = self.app() {
            app.frame.theme.zoom(percent);
            crate::table::fit_columns_later(&app.w.table, &super::widgets::COLUMNS);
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

impl SendView for GtkSendView {
    fn set_fields(&mut self, fields: &SendFields) {
        let Some(app) = self.app() else { return };
        let w = &app.w;
        set_text(&w.host, &fields.host);
        set_text(
            &w.port,
            &fields.port.map(|p| p.to_string()).unwrap_or_default(),
        );
        let at = u32::from(fields.sessions.max(1)) - 1;
        if w.sessions.selected() != at {
            w.sessions.set_selected(at);
        }
        let key = fields
            .key_file
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        set_text(&w.key, &key);
    }

    fn set_rows(&mut self, rows: &[RowView]) {
        let Some(app) = self.app() else { return };
        let objects: Vec<RowObject> = rows.iter().map(RowObject::new).collect();
        let store = &app.w.store;
        store.splice(0, store.n_items(), &objects);
    }

    fn set_row(&mut self, index: usize, row: &RowView) {
        let Some(app) = self.app() else { return };
        let item = u32::try_from(index)
            .ok()
            .and_then(|i| app.w.store.item(i))
            .and_downcast::<RowObject>();
        if let Some(item) = item {
            item.show(row);
        }
    }

    fn set_selection(&mut self, rows: &[usize]) {
        let Some(app) = self.app() else { return };
        let w = &app.w;
        if w.selected() == rows {
            return;
        }
        let set = gtk4::Bitset::new_empty();
        for r in rows {
            if let Ok(r) = u32::try_from(*r) {
                set.add(r);
            }
        }
        let mask = gtk4::Bitset::new_range(0, w.store.n_items());
        w.selection.set_selection(&set, &mask);
    }

    fn set_details(&mut self, text: &str) {
        if let Some(app) = self.app() {
            app.w.details.set_text(text);
        }
    }

    fn set_controls(&mut self, states: &[(SendControl, Enabled)]) {
        let Some(app) = self.app() else { return };
        for (control, widget) in app.w.controls(&app.frame.profiles) {
            let Some((_, enabled)) = states.iter().find(|(c, _)| *c == control) else {
                continue;
            };
            crate::widgets::render(widget, Program::Send, Control::Send(control), *enabled);
        }
    }
}
