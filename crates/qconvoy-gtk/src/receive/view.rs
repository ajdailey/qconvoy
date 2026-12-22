//! `GtkReceiveView`: the `ReceiveView` and `WindowView` of
//! `qconvoy-receive`. Every method renders what the controller passes and
//! decides nothing; the `WindowView` calls go to the shared frame.

use std::rc::{Rc, Weak};

use gtk4::prelude::*;
use qconvoy_app::catalog;
use qconvoy_app::connection::Connection;
use qconvoy_app::enablement::Enabled;
use qconvoy_app::fields::ReceiveFields;
use qconvoy_app::keymap::{CommandId, Program};
use qconvoy_app::labels::Control;
use qconvoy_app::prefs::Theme;
use qconvoy_app::receive::{ReceiveControl, ReceivedRow};
use qconvoy_app::view::{Ask, AskId, ReceiveView, Request, WindowView};

use super::App;
use super::row::ReceivedObject;
use crate::widgets::set_text;

/// The view of the Receive window.
pub struct GtkReceiveView {
    app: Weak<App>,
}

impl GtkReceiveView {
    /// A view over the window of `app`.
    pub fn new(app: Weak<App>) -> GtkReceiveView {
        GtkReceiveView { app }
    }

    fn app(&self) -> Option<Rc<App>> {
        self.app.upgrade()
    }
}

fn path_text(path: Option<&std::path::Path>) -> String {
    path.map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl WindowView for GtkReceiveView {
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
            crate::widgets::square_later(&app.w.staging_reset);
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

impl ReceiveView for GtkReceiveView {
    fn set_fields(&mut self, fields: &ReceiveFields) {
        let Some(app) = self.app() else { return };
        let w = &app.w;
        set_text(
            &w.bind,
            &fields.bind.map(|a| a.to_string()).unwrap_or_default(),
        );
        set_text(
            &w.port,
            &fields.port.map(|p| p.to_string()).unwrap_or_default(),
        );
        set_text(&w.allow, &fields.allow);
        set_text(&w.landing, &path_text(fields.landing_dir.as_deref()));
        set_text(&w.staging, &path_text(fields.staging_dir.as_deref()));
        let default = fields
            .default_staging()
            .map(|p| catalog::staging_default(&p.to_string_lossy()));
        w.staging.set_placeholder_text(default.as_deref());
        reset_state(&app.frame.window, w);
        set_text(&w.key, &path_text(fields.key_file.as_deref()));
    }

    fn received_added(&mut self, row: &ReceivedRow) {
        if let Some(app) = self.app() {
            app.w.store.append(&ReceivedObject::new(row));
        }
    }

    fn received_removed(&mut self, ids: &[u64]) {
        let Some(app) = self.app() else { return };
        let mut at: Vec<u32> = ids.iter().filter_map(|id| app.w.position(*id)).collect();
        at.sort_unstable();
        // Runs of adjacent rows leave in one splice, last run first.
        let empty: [ReceivedObject; 0] = [];
        while let Some(&end) = at.last() {
            let mut start = end;
            at.pop();
            while at.last() == Some(&start.saturating_sub(1)) && start > 0 {
                start -= 1;
                at.pop();
            }
            app.w.store.splice(start, end - start + 1, &empty);
        }
    }

    fn set_controls(&mut self, states: &[(ReceiveControl, Enabled)]) {
        let Some(app) = self.app() else { return };
        let controls: Vec<_> = app
            .w
            .controls(&app.frame.profiles)
            .into_iter()
            .map(|(c, w)| (Control::Receive(c), w))
            .collect();
        let states: Vec<_> = states
            .iter()
            .map(|(c, e)| (Control::Receive(*c), *e))
            .collect();
        app.frame.handoff.render(
            &app.frame.window,
            &controls,
            &states,
            |w, control, enabled| crate::widgets::render(w, Program::Receive, control, enabled),
        );
        reset_state(&app.frame.window, &app.w);
    }

    fn set_allow_error(&mut self, error: Option<&str>) {
        let Some(app) = self.app() else { return };
        let (field, label) = (&app.w.allow, &app.w.allow_error);
        label.set_text(error.unwrap_or_default());
        label.set_tooltip_text(error);
        label.set_visible(error.is_some());
        if error.is_some() {
            field.add_css_class("error");
        } else {
            field.remove_css_class("error");
        }
        let invalid = if error.is_some() {
            gtk4::AccessibleInvalidState::True
        } else {
            gtk4::AccessibleInvalidState::False
        };
        field.update_state(&[gtk4::accessible::State::Invalid(invalid)]);
    }
}

/// Enables the staging clear button while a staging folder is chosen and
/// the field is enabled; its tooltip says which.
fn reset_state(window: &gtk4::ApplicationWindow, w: &super::widgets::Widgets) {
    let chosen = !w.staging.text().is_empty();
    let on = chosen && w.staging.is_sensitive();
    if !on {
        crate::focus::leave(window, &w.staging_reset);
    }
    w.staging_reset.set_sensitive(on);
    w.staging_reset.set_tooltip_text(Some(if chosen {
        catalog::STAGING_RESET_HINT
    } else {
        catalog::STAGING_RESET_DEFAULT
    }));
}
