//! The keyboard focus when a render disables the control holding it: GTK
//! clears the window's focus when the focused widget turns insensitive.

use std::cell::RefCell;

use gtk4::glib;
use gtk4::prelude::*;
use qconvoy_app::enablement::{self, Enabled};
use qconvoy_app::labels::Control;

/// A waiting handoff: the control to move to and the widget the focus
/// waits on.
type Pending = (
    glib::WeakRef<gtk4::Widget>,
    Option<glib::WeakRef<gtk4::Widget>>,
);

/// One window's focus handoff, held until its control is enabled.
#[derive(Default)]
pub struct Handoff(RefCell<Option<Pending>>);

fn holds(focus: &gtk4::Widget, w: &gtk4::Widget) -> bool {
    focus == w || focus.is_ancestor(w)
}

impl Handoff {
    /// Renders `states`, the changed states of some of the window's
    /// `controls`, through `render`, enabled ones first. When the render
    /// disables the control holding the focus, the focus first moves to the
    /// first enabled one of its [`enablement::takeovers`], else to the next
    /// control in Tab order that stays enabled, and on to the first takeover
    /// at the first later render that enables it while the focus has not
    /// moved. The takeovers are looked up in `controls`: a render carries
    /// only the states that changed, so an unchanged takeover is not in
    /// `states`.
    pub fn render(
        &self,
        window: &impl IsA<gtk4::Window>,
        controls: &[(Control, &gtk4::Widget)],
        states: &[(Control, Enabled)],
        render: impl Fn(&gtk4::Widget, Control, Enabled),
    ) {
        let window = window.upcast_ref::<gtk4::Window>();
        let items: Vec<(Control, gtk4::Widget, Enabled)> = controls
            .iter()
            .filter_map(|(c, w)| {
                let (_, e) = states.iter().find(|(s, _)| s == c)?;
                Some((*c, (*w).clone(), *e))
            })
            .collect();
        let pending = self.0.take();
        let focus = gtk4::prelude::GtkWindowExt::focus(window);
        let held = focus.as_ref().and_then(|f| {
            items
                .iter()
                .find(|(_, w, e)| e.is_err() && w.is_sensitive() && holds(f, w))
        });
        for (c, w, e) in items.iter().filter(|(_, _, e)| e.is_ok()) {
            render(w, *c, *e);
        }
        if let Some((c, _, _)) = held {
            let takeovers: Vec<gtk4::Widget> = enablement::takeovers(*c)
                .iter()
                .filter_map(|t| controls.iter().find(|(c, _)| c == t))
                .map(|(_, w)| (*w).clone())
                .collect();
            match takeovers.iter().find(|t| t.is_sensitive()) {
                Some(t) => {
                    t.grab_focus();
                }
                None => {
                    let off: Vec<&gtk4::Widget> = items
                        .iter()
                        .filter(|(_, _, e)| e.is_err())
                        .map(|(_, w, _)| w)
                        .collect();
                    move_on(window, &off);
                    if let Some(t) = takeovers.first() {
                        let at = gtk4::prelude::GtkWindowExt::focus(window);
                        self.0
                            .replace(Some((t.downgrade(), at.map(|a| a.downgrade()))));
                    }
                }
            }
        }
        for (c, w, e) in items.iter().filter(|(_, _, e)| e.is_err()) {
            render(w, *c, *e);
        }
        if held.is_some() {
            return;
        }
        if let Some((to, at)) = pending {
            let now = gtk4::prelude::GtkWindowExt::focus(window);
            if now != at.as_ref().and_then(glib::WeakRef::upgrade) {
                return;
            }
            match to.upgrade() {
                Some(t) if t.is_sensitive() => {
                    t.grab_focus();
                }
                Some(_) => {
                    self.0.replace(Some((to, at)));
                }
                None => {}
            }
        }
    }
}

/// Moves the focus off `widget` before the caller disables it, as Tab
/// does; does nothing when the focus is elsewhere.
pub fn leave(window: &impl IsA<gtk4::Window>, widget: &impl IsA<gtk4::Widget>) {
    let window = window.upcast_ref::<gtk4::Window>();
    let widget = widget.upcast_ref::<gtk4::Widget>();
    if gtk4::prelude::GtkWindowExt::focus(window).is_some_and(|f| holds(&f, widget)) {
        move_on(window, &[widget]);
    }
}

/// Moves the focus forward as Tab does, wrapping at the end, past every
/// widget in `off`.
fn move_on(window: &gtk4::Window, off: &[&gtk4::Widget]) {
    for _ in 0..64 {
        if !window.child_focus(gtk4::DirectionType::TabForward) {
            gtk4::prelude::GtkWindowExt::set_focus(window, None::<&gtk4::Widget>);
            if !window.child_focus(gtk4::DirectionType::TabForward) {
                return;
            }
        }
        match gtk4::prelude::GtkWindowExt::focus(window) {
            Some(f) if off.iter().any(|w| holds(&f, w)) => {}
            _ => return,
        }
    }
}
