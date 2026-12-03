//! The keyboard focus when a render disables the control holding it:
//! AppKit leaves a disabled control first responder, where Space and Enter
//! press nothing and Tab moves on from a dead stop.

use std::cell::RefCell;

use objc2::Message;
use objc2::rc::{Retained, Weak};
use objc2_app_kit::{NSControl, NSView, NSWindow};
use qconvoy_app::enablement::{self, Enabled};
use qconvoy_app::labels::Control;

use crate::sys;

/// A waiting handoff: the control to move to and the view the focus waits
/// on.
type Pending = (Weak<NSControl>, Option<Weak<NSView>>);

/// One window's focus handoff, held until its control is enabled.
#[derive(Default)]
pub struct Handoff(RefCell<Option<Pending>>);

/// True when the first responder of `window` is `view` or inside it (a
/// text field's editor while it edits).
fn holds(window: &NSWindow, view: &NSView) -> bool {
    sys::first_responder(window).is_some_and(|f| &*f == view || f.isDescendantOf(view))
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
        window: &NSWindow,
        controls: &[(Control, Retained<NSControl>)],
        states: &[(Control, Enabled)],
        render: impl Fn(&NSControl, Control, Enabled),
    ) {
        let items: Vec<(Control, &NSControl, Enabled)> = controls
            .iter()
            .filter_map(|(c, w)| {
                let (_, e) = states.iter().find(|(s, _)| s == c)?;
                Some((*c, w.as_ref(), *e))
            })
            .collect();
        let pending = self.0.take();
        let held = items
            .iter()
            .find(|(_, w, e)| e.is_err() && w.isEnabled() && holds(window, w));
        for (c, w, e) in items.iter().filter(|(_, _, e)| e.is_ok()) {
            render(w, *c, *e);
        }
        if let Some((c, _, _)) = held {
            let takeovers: Vec<Retained<NSControl>> = enablement::takeovers(*c)
                .iter()
                .filter_map(|t| controls.iter().find(|(c, _)| c == t))
                .map(|(_, w)| w.clone())
                .collect();
            let moved = takeovers
                .iter()
                .any(|t| t.isEnabled() && window.makeFirstResponder(Some(t)));
            if !moved {
                let off: Vec<&NSView> = items
                    .iter()
                    .filter(|(_, _, e)| e.is_err())
                    .map(|(_, w, _)| (*w).as_ref())
                    .collect();
                move_on(window, &off);
                if let Some(t) = takeovers.first() {
                    let at = sys::focus_owner(window).map(|a| Weak::from_retained(&a));
                    self.0.replace(Some((Weak::from_retained(t), at)));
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
            let now = sys::focus_owner(window);
            if now.as_deref() != at.as_ref().and_then(Weak::load).as_deref() {
                return;
            }
            match to.load() {
                Some(t) if t.isEnabled() => {
                    window.makeFirstResponder(Some(&t));
                }
                Some(_) => {
                    self.0.replace(Some((to, at)));
                }
                None => {}
            }
        }
    }
}

/// Moves the focus off `view` before the caller disables it, as Tab does;
/// does nothing when the focus is elsewhere.
pub fn leave(window: &NSWindow, view: &NSView) {
    if holds(window, view) {
        move_on(window, &[view]);
    }
}

/// Moves the focus forward as Tab does, past every view in `off`.
fn move_on(window: &NSWindow, off: &[&NSView]) {
    for _ in 0..64 {
        let Some(from) = sys::first_responder(window) else {
            return;
        };
        // A text field's editor: Tab moves on from the field itself.
        let from = off
            .iter()
            .find(|v| from.isDescendantOf(v))
            .map_or(from, |v| (*v).retain());
        window.selectKeyViewFollowingView(&from);
        match sys::first_responder(window) {
            Some(f) if f == from => return,
            Some(f) if off.iter().any(|v| &*f == *v || f.isDescendantOf(v)) => {}
            _ => return,
        }
    }
}
