//! `WinReceiveView`: the `ReceiveView` and `WindowView` of
//! `qconvoy-receive`. Every method renders what the controller passes and
//! decides nothing; the `WindowView` calls go to the shared frame.

use std::rc::{Rc, Weak};

use qconvoy_app::catalog;
use qconvoy_app::connection::Connection;
use qconvoy_app::enablement::{self, Enabled};
use qconvoy_app::fields::ReceiveFields;
use qconvoy_app::keymap::CommandId;
use qconvoy_app::labels::Control;
use qconvoy_app::prefs::Theme;
use qconvoy_app::receive::{ReceiveControl, ReceivedRow};
use qconvoy_app::view::{Ask, AskId, ReceiveView, Request, WindowView};

use super::{App, Row};
use crate::sys::Hwnd;
use crate::sys::controls;

/// The view of the Receive window.
pub struct WinReceiveView {
    app: Weak<App>,
}

impl WinReceiveView {
    /// A view over the window of `app`.
    pub fn new(app: Weak<App>) -> WinReceiveView {
        WinReceiveView { app }
    }

    fn app(&self) -> Option<Rc<App>> {
        self.app.upgrade()
    }
}

/// Sets `hwnd`'s text unless it already reads `text`, so the caret stays.
pub fn set_text(hwnd: Hwnd, text: &str) {
    if hwnd.text() != text {
        hwnd.set_text(text);
    }
}

fn path_text(path: Option<&std::path::Path>) -> String {
    path.map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Enables the staging reset button while a folder is chosen and the
/// staging field is enabled (`field`, else its last rendered state), and
/// sets its tooltip: the hint, the field's disabled reason, or that the
/// default is in use.
fn reset_state(app: &App, field: Option<Enabled>) {
    let w = &app.w;
    if let Some(f) = field {
        app.staging_field.set(f);
    }
    let field = app.staging_field.get();
    let chosen = app.staging_set.get();
    let on = field.is_ok() && chosen;
    if w.staging_reset.enabled() != on {
        w.staging_reset.enable(on);
    }
    match field {
        Err(_) => app.frame.tip(
            w.staging_reset,
            Control::Receive(ReceiveControl::StagingField),
            field,
        ),
        Ok(()) if chosen => app
            .frame
            .tips
            .set(w.staging_reset, catalog::STAGING_RESET_HINT),
        Ok(()) => app
            .frame
            .tips
            .set(w.staging_reset, catalog::STAGING_RESET_DEFAULT),
    }
}

impl WindowView for WinReceiveView {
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
        let Some(app) = self.app() else { return };
        app.frame.set_commands(states);
        if let Some((_, _, Some(on))) = states.iter().find(|s| s.0 == CommandId::ReceiveAtStartup) {
            controls::set_checked(app.w.at_startup, *on);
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

impl ReceiveView for WinReceiveView {
    fn set_fields(&mut self, fields: &ReceiveFields) {
        let Some(app) = self.app() else { return };
        let w = &app.w;
        set_text(
            w.bind,
            &fields.bind.map(|a| a.to_string()).unwrap_or_default(),
        );
        set_text(
            w.port,
            &fields.port.map(|p| p.to_string()).unwrap_or_default(),
        );
        set_text(w.allow, &fields.allow);
        set_text(w.landing, &path_text(fields.landing_dir.as_deref()));
        set_text(w.staging, &path_text(fields.staging_dir.as_deref()));
        let default = fields
            .default_staging()
            .map(|p| catalog::staging_default(&p.to_string_lossy()))
            .unwrap_or_default();
        controls::set_cue(w.staging, &default);
        app.staging_set.set(fields.staging_dir.is_some());
        let before = Hwnd::focused();
        reset_state(&app, None);
        app.frame.keep_focus(before, &[]);
        set_text(w.key, &path_text(fields.key_file.as_deref()));
    }

    fn received_added(&mut self, row: &ReceivedRow) {
        let Some(app) = self.app() else { return };
        let n = {
            let mut rows = app.rows.borrow_mut();
            rows.push_back(Row {
                id: row.id,
                cells: [
                    row.time.clone(),
                    row.name.clone(),
                    catalog::size_text(row.size),
                    row.from.clone(),
                ],
            });
            rows.len()
        };
        controls::set_count(app.w.table, n);
    }

    fn received_removed(&mut self, ids: &[u64]) {
        let Some(app) = self.app() else { return };
        // A set: Remove from Log on a full log passes 10,000 ids.
        let gone: std::collections::BTreeSet<u64> = ids.iter().copied().collect();
        let n = {
            let mut rows = app.rows.borrow_mut();
            if ids.len() == 1 && rows.front().is_some_and(|r| Some(&r.id) == ids.first()) {
                rows.pop_front();
            } else {
                rows.retain(|r| !gone.contains(&r.id));
            }
            rows.len()
        };
        controls::set_count(app.w.table, n);
        // The table selects by position: select the kept ids where they are now.
        let keep: Vec<usize> = app
            .selected
            .borrow()
            .iter()
            .filter(|id| !gone.contains(id))
            .filter_map(|id| app.position(*id))
            .collect();
        controls::select_rows(app.w.table, &keep);
    }

    fn set_controls(&mut self, states: &[(ReceiveControl, Enabled)]) {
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
            app.frame.tip(hwnd, Control::Receive(control), *enabled);
            if control == ReceiveControl::StagingField {
                reset_state(&app, Some(*enabled));
            }
        }
        let takeovers: Vec<Hwnd> = all
            .iter()
            .find(|(_, h)| *h == before)
            .map(|(c, _)| enablement::takeovers(Control::Receive(*c)))
            .unwrap_or_default()
            .iter()
            .filter_map(|t| all.iter().find(|(c, _)| Control::Receive(*c) == *t))
            .map(|(_, h)| *h)
            .collect();
        app.frame.keep_focus(before, &takeovers);
    }

    fn set_allow_error(&mut self, error: Option<&str>) {
        let Some(app) = self.app() else { return };
        let label = app.w.allow_error;
        set_text(label, error.unwrap_or_default());
        app.frame.tips.set(label, error.unwrap_or_default());
        label.show(error.is_some());
    }
}
