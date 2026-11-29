//! `GtkSendView`: the `SendView` and `WindowView` of `qconvoy-send`. Every
//! method renders what the controller passes and decides nothing; a request
//! is carried out without waiting.

use std::rc::{Rc, Weak};

use gtk4::glib;
use gtk4::prelude::*;
use qconvoy_app::catalog;
use qconvoy_app::enablement::Enabled;
use qconvoy_app::fields::SendFields;
use qconvoy_app::keymap::{CommandId, KeyForm, Program};
use qconvoy_app::labels::{self, Control};
use qconvoy_app::prefs::Theme;
use qconvoy_app::send::{RowView, SendControl};
use qconvoy_app::view::{Ask, AskId, Request, SendView, WindowView};

use super::App;
use super::row::RowObject;
use crate::{about, dialogs, open};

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

fn set_text(entry: &gtk4::Entry, text: &str) {
    if entry.text() != text {
        entry.set_text(text);
    }
}

impl WindowView for GtkSendView {
    fn set_busy(&mut self, busy: bool) {
        if let Some(app) = self.app() {
            app.busy.set(busy);
            app.render_cursor();
        }
    }

    fn set_status(&mut self, text: &str) {
        if let Some(app) = self.app() {
            app.w.status.set_text(text);
        }
    }

    fn set_theme(&mut self, theme: Theme) {
        if let Some(app) = self.app() {
            app.theme.apply(theme);
        }
    }

    fn set_zoom(&mut self, percent: u16) {
        if let Some(app) = self.app() {
            app.theme.zoom(percent);
        }
    }

    fn set_profiles(&mut self, names: &[String], selected: Option<usize>) {
        let Some(app) = self.app() else { return };
        let list = &app.w.profile_names;
        let shown: Vec<&str> = if names.is_empty() {
            vec![catalog::NO_PROFILE]
        } else {
            names.iter().map(String::as_str).collect()
        };
        list.splice(0, list.n_items(), &shown);
        // With no profile the one placeholder row shows; selecting it
        // switches nothing.
        let at = match selected.and_then(|i| u32::try_from(i).ok()) {
            Some(i) => i,
            None if names.is_empty() => 0,
            None => gtk4::INVALID_LIST_POSITION,
        };
        app.w.profiles.set_selected(at);
    }

    fn set_fingerprint(&mut self, text: Option<&str>) {
        if let Some(app) = self.app() {
            app.w.fingerprint.set_text(text.unwrap_or(""));
        }
    }

    fn set_commands(&mut self, states: &[(CommandId, Enabled, Option<bool>)]) {
        if let Some(app) = self.app() {
            app.w.actions.render(states);
        }
    }

    fn ask(&mut self, id: AskId, ask: Ask) {
        let Some(app) = self.app() else { return };
        let window: gtk4::Window = app.w.window.clone().upcast();
        let weak = Rc::downgrade(&app);
        let respond: dialogs::Respond = Rc::new(move |id, answer| {
            if let Some(app) = weak.upgrade() {
                // A chooser answers from the main loop, never inside a
                // controller call; the answer still waits for the loop so a
                // dialog closed from a controller call cannot re-enter it.
                glib::idle_add_local_once(move || {
                    app.shell.with("answer", |c| c.answer(id, answer));
                });
            }
        });
        if let Ask::Update(update) = ask {
            let weak = Rc::downgrade(&app);
            let options = Rc::new(move |at_startup, channel| {
                if let Some(app) = weak.upgrade() {
                    app.shell.with("update-options", |c| {
                        c.set_update_options(at_startup, channel)
                    });
                }
            });
            about::update(&window, &update, options, dialogs::once(respond, id));
        } else {
            dialogs::ask(&window, id, ask, respond);
        }
    }

    fn request(&mut self, request: Request) {
        let Some(app) = self.app() else { return };
        let window: gtk4::Window = app.w.window.clone().upcast();
        match request {
            Request::CopyText(text) => window.clipboard().set_text(&text),
            Request::ShowInFolder(path) => {
                app.opening();
                open::containing_folder(&window, &path, app.fail_open(&path));
            }
            Request::OpenFolder(path) => {
                app.opening();
                open::folder(&window, &path, app.fail_open(&path));
            }
            Request::OpenUrl(url) => {
                app.opening();
                let fail = app.fail_open(std::path::Path::new(&url));
                open::uri(&window, &url, fail);
            }
            Request::About(model) => {
                let weak = Rc::downgrade(&app);
                let open_url = Rc::new(move |url: String| {
                    if let Some(app) = weak.upgrade() {
                        app.open_url(&url);
                    }
                });
                about::about(&window, &model, "qconvoy", app.theme.dark(), open_url);
            }
            Request::ManageProfiles => {
                let text = catalog::not_available(&qconvoy_app::keymap::display(catalog::command(
                    CommandId::ManageProfiles,
                )));
                app.w.status.set_text(&text);
            }
            Request::ShowKeyText(key) => dialogs::show_key(&window, key),
            Request::Announce(text) => {
                app.w.status.set_text(&text);
                app.w
                    .status
                    .update_property(&[gtk4::accessible::Property::Label(&text)]);
            }
            Request::CloseWindow => {
                // Closing runs the ordered quit, which takes the controller;
                // it must not run inside this controller call.
                glib::idle_add_local_once(move || app.w.window.close());
            }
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
        w.sessions.set_value(f64::from(fields.sessions));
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
        for (control, widget) in app.w.controls() {
            let Some((_, enabled)) = states.iter().find(|(c, _)| *c == control) else {
                continue;
            };
            widget.set_sensitive(enabled.is_ok());
            let tip = labels::tooltip(
                Program::Send,
                Control::Send(control),
                KeyForm::Gtk,
                *enabled,
            );
            if widget.tooltip_text().as_deref() != Some(tip.as_str()) {
                widget.set_tooltip_text(Some(&tip));
            }
        }
    }
}
