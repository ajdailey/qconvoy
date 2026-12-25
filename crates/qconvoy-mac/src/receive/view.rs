//! `MacReceiveView`: the `ReceiveView` and `WindowView` of
//! `qconvoy-receive`. Every method renders what the controller passes and
//! decides nothing; the `WindowView` calls go to the shared frame.

use std::rc::{Rc, Weak};

use objc2_app_kit::{NSControlStateValueOff, NSControlStateValueOn, NSTableViewAnimationOptions};
use objc2_foundation::NSIndexSet;
use qconvoy_app::catalog;
use qconvoy_app::connection::Connection;
use qconvoy_app::enablement::Enabled;
use qconvoy_app::fields::ReceiveFields;
use qconvoy_app::keymap::{CommandId, Program};
use qconvoy_app::labels::Control;
use qconvoy_app::parts;
use qconvoy_app::prefs::Theme;
use qconvoy_app::receive::{ReceiveControl, ReceivedRow};
use qconvoy_app::view::{Ask, AskId, ReceiveView, Request, WindowView};

use super::App;
use super::widgets::Shown;
use crate::widgets::{self, set_text};
use crate::{focus, menus};

/// The view of the Receive window.
pub struct MacReceiveView {
    app: Weak<App>,
}

impl MacReceiveView {
    /// A view over the window of `app`.
    pub fn new(app: Weak<App>) -> MacReceiveView {
        MacReceiveView { app }
    }

    fn app(&self) -> Option<Rc<App>> {
        self.app.upgrade()
    }
}

fn path_text(path: Option<&std::path::Path>) -> String {
    path.map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl WindowView for MacReceiveView {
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
            crate::table::zoom(&app.w.table);
            parts::mark("table-zoom");
            app.frame.layout();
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
        let Some(app) = self.app() else { return };
        app.frame.set_commands(states);
        menus::render(&app.w.context, states);
        if let Some((_, _, Some(on))) = states
            .iter()
            .find(|(id, _, _)| *id == CommandId::ReceiveAtStartup)
        {
            app.w.at_startup.setState(if *on {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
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

impl ReceiveView for MacReceiveView {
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
        crate::sys::placeholder::set(&w.staging, default.as_deref());
        reset_state(&app);
        set_text(&w.key, &path_text(fields.key_file.as_deref()));
    }

    fn received_added(&mut self, row: &ReceivedRow) {
        let Some(app) = self.app() else { return };
        let at = {
            let mut rows = app.w.rows.borrow_mut();
            rows.push_back(Shown {
                id: row.id,
                cells: [
                    row.time.clone(),
                    row.name.clone(),
                    catalog::size_text(row.size),
                    row.from.clone(),
                ],
            });
            rows.len() - 1
        };
        // A cell-based table takes inserts and removals only between
        // `beginUpdates` and `endUpdates`.
        app.w.table.beginUpdates();
        app.w.table.insertRowsAtIndexes_withAnimation(
            &NSIndexSet::indexSetWithIndex(at),
            NSTableViewAnimationOptions::empty(),
        );
        app.w.table.endUpdates();
    }

    fn received_removed(&mut self, ids: &[u64]) {
        let Some(app) = self.app() else { return };
        let mut at: Vec<usize> = ids.iter().filter_map(|id| app.w.position(*id)).collect();
        at.sort_unstable();
        at.dedup();
        let set = objc2_foundation::NSMutableIndexSet::new();
        {
            let mut rows = app.w.rows.borrow_mut();
            for i in at.iter().rev() {
                rows.remove(*i);
                set.addIndex(*i);
            }
        }
        app.w.table.beginUpdates();
        app.w
            .table
            .removeRowsAtIndexes_withAnimation(&set, NSTableViewAnimationOptions::empty());
        app.w.table.endUpdates();
    }

    fn set_controls(&mut self, states: &[(ReceiveControl, Enabled)]) {
        let Some(app) = self.app() else { return };
        let controls: Vec<_> = app
            .w
            .controls(&app.frame.profiles)
            .into_iter()
            .map(|(c, v)| (Control::Receive(c), v))
            .collect();
        let states: Vec<_> = states
            .iter()
            .map(|(c, e)| (Control::Receive(*c), *e))
            .collect();
        app.frame.handoff.render(
            &app.frame.window,
            &controls,
            &states,
            |v, control, enabled| widgets::render(v, Program::Receive, control, enabled),
        );
        reset_state(&app);
    }

    fn set_allow_error(&mut self, error: Option<&str>) {
        let Some(app) = self.app() else { return };
        let label = &app.w.allow_error;
        set_text(label, error.unwrap_or_default());
        widgets::tip(label, error.unwrap_or_default());
        label.setHidden(error.is_none());
    }
}

/// Enables the staging clear button while a staging folder is chosen and
/// the field is enabled; its tooltip says which.
fn reset_state(app: &App) {
    let w = &app.w;
    let chosen = !w.staging.stringValue().is_empty();
    let on = chosen && w.staging.isEnabled();
    if !on {
        focus::leave(&app.frame.window, &w.staging_reset);
    }
    w.staging_reset.setEnabled(on);
    widgets::tip(
        &w.staging_reset,
        if chosen {
            catalog::STAGING_RESET_HINT
        } else {
            catalog::STAGING_RESET_DEFAULT
        },
    );
}
