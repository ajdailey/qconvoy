//! `GtkSendView`: the `SendView` and `WindowView` of `qconvoy-send`. Every
//! method renders what the controller passes and decides nothing; the
//! `WindowView` calls go to the shared frame.

use std::ops::Range;
use std::rc::{Rc, Weak};

use gtk4::prelude::*;
use gtk4::{gio, glib};
use qconvoy_app::connection::Connection;
use qconvoy_app::enablement::Enabled;
use qconvoy_app::fields::SendFields;
use qconvoy_app::keymap::{CommandId, Program};
use qconvoy_app::labels::Control;
use qconvoy_app::parts;
use qconvoy_app::prefs::Theme;
use qconvoy_app::send::{RowView, SendControl, change};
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

    fn set_connection(&mut self, state: Connection, _announce: bool) {
        if let Some(app) = self.app() {
            app.frame.indicator.set(state);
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

    fn rows_inserted(&mut self, at: usize, rows: &[RowView]) {
        let Some(app) = self.app() else { return };
        let objects: Vec<RowObject> = rows.iter().map(RowObject::new).collect();
        parts::mark("gtk-rows");
        let store = app.w.store();
        let at = u32::try_from(at).unwrap_or(u32::MAX).min(store.n_items());
        store.splice(at, 0, &objects);
    }

    fn rows_removed(&mut self, ranges: &[Range<usize>]) {
        let Some(app) = self.app() else { return };
        let (Some(first), Some(last)) = (ranges.first(), ranges.last()) else {
            return;
        };
        let store = app.w.store();
        if ranges.len() == 1
            && first.start == 0
            && first.end >= usize::try_from(store.n_items()).unwrap_or(usize::MAX)
        {
            if app.w.swap_store() {
                release_later(&app);
            }
            parts::mark("gtk-swap");
            return;
        }
        // One splice over the whole span: one items-changed however many
        // ranges.
        let span = first.start..last.end;
        let mut kept: Vec<glib::Object> = items(&store, span.clone());
        let mut local: Vec<Range<usize>> = ranges.to_vec();
        for r in &mut local {
            *r = r.start.saturating_sub(span.start)..r.end.saturating_sub(span.start);
        }
        let gone = change::take(&mut kept, &local);
        splice(&store, span, &kept);
        parts::mark("gtk-splice");
        if app.w.hold(gone) {
            release_later(&app);
        }
        parts::mark("gtk-hold");
    }

    fn rows_moved(&mut self, order: &[Range<usize>]) {
        let Some(app) = self.app() else { return };
        let store = &app.w.store();
        // A store splice costs per row it removes and adds, in GTK: move
        // only the blocks that leave their place.
        if let Some(blocks) = change::blocks(order) {
            let moving: Vec<Vec<glib::Object>> = blocks
                .iter()
                .map(|(r, _)| items(store, r.clone()))
                .collect();
            let mut gone: Vec<Range<usize>> = blocks.iter().map(|(r, _)| r.clone()).collect();
            gone.sort_by_key(|r| r.start);
            for r in gone.into_iter().rev() {
                splice(store, r, &[]);
            }
            for ((_, at), rows) in blocks.iter().zip(&moving) {
                splice(store, *at..*at, rows);
            }
            parts::mark("gtk-splice");
            return;
        }
        let span = change::span(order);
        let old = items(store, span.clone());
        let start = span.start;
        let moved: Vec<glib::Object> = change::within(order, span.clone())
            .filter_map(|i| old.get(i.wrapping_sub(start)).cloned())
            .collect();
        if !moved.is_empty() {
            splice(store, span, &moved);
        }
        parts::mark("gtk-splice");
    }

    fn set_row(&mut self, index: usize, row: &RowView) {
        let Some(app) = self.app() else { return };
        let item = u32::try_from(index)
            .ok()
            .and_then(|i| app.w.store().item(i))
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
        for r in change::runs(rows) {
            if let (Ok(start), Ok(len)) = (u32::try_from(r.start), u32::try_from(r.len())) {
                set.add_range(start, len);
            }
        }
        let mask = gtk4::Bitset::new_range(0, w.store().n_items());
        w.selection.set_selection(&set, &mask);
    }

    fn set_details(&mut self, text: &str) {
        if let Some(app) = self.app() {
            app.w.details.set_text(text);
        }
    }

    fn set_controls(&mut self, states: &[(SendControl, Enabled)]) {
        let Some(app) = self.app() else { return };
        let controls: Vec<_> = app
            .w
            .controls(&app.frame.profiles)
            .into_iter()
            .map(|(c, w)| (Control::Send(c), w))
            .collect();
        let states: Vec<_> = states
            .iter()
            .map(|(c, e)| (Control::Send(*c), *e))
            .collect();
        app.frame.handoff.render(
            &app.frame.window,
            &controls,
            &states,
            |w, control, enabled| crate::widgets::render(w, Program::Send, control, enabled),
        );
    }
}

/// The store's objects at `span`.
fn items(store: &gio::ListStore, span: Range<usize>) -> Vec<glib::Object> {
    span.filter_map(|i| u32::try_from(i).ok().and_then(|i| store.item(i)))
        .collect()
}

/// Replaces the store's objects at `span` with `with`.
fn splice(store: &gio::ListStore, span: Range<usize>, with: &[glib::Object]) {
    if let (Ok(at), Ok(n)) = (u32::try_from(span.start), u32::try_from(span.len())) {
        store.splice(at, n.min(store.n_items().saturating_sub(at)), with);
    }
}

/// Rows a release task finalizes.
const RELEASE_CHUNK: u32 = 2_000;

/// Releases the held rows, [`RELEASE_CHUNK`] per idle UI task: GTK
/// finalizes a row object in the task that drops its last reference, and
/// finalizing 100,000 takes up to half the task bound in a release build.
fn release_later(app: &Rc<App>) {
    let app = Rc::downgrade(app);
    glib::idle_add_local(move || {
        let Some(app) = app.upgrade() else {
            return glib::ControlFlow::Break;
        };
        let mut more = true;
        app.frame.shell.run("release-rows", || {
            more = app.w.release(RELEASE_CHUNK);
            parts::mark("release");
        });
        if more {
            glib::ControlFlow::Continue
        } else {
            glib::ControlFlow::Break
        }
    });
}
