//! The window chrome both programs share: menu bar, actions, profile
//! switcher, fingerprint and status bar with the connection indicator.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk4::glib;
use gtk4::prelude::*;
use qconvoy_app::catalog::{self, Text};
use qconvoy_app::keymap::{CommandId, Program};
use qconvoy_app::labels::{self, Control, Part};

use super::icon_name;
use crate::icons::Icons;
use crate::indicator::Indicator;
use crate::menus::{self, Actions};
use crate::widgets::{describe, row};

/// The widgets both windows have.
pub struct Chrome {
    /// The main window.
    pub window: gtk4::ApplicationWindow,
    /// The window actions.
    pub actions: Actions,
    /// The inked UI icons.
    pub icons: Rc<Icons>,
    /// The menu bar.
    pub bar: gtk4::PopoverMenuBar,
    /// The profile switcher.
    pub profiles: gtk4::DropDown,
    /// The switcher's names.
    pub profile_names: gtk4::StringList,
    /// The key fingerprint.
    pub fingerprint: gtk4::Entry,
    /// The status line.
    pub status: gtk4::Label,
    /// The connection indicator before the status line.
    pub indicator: Rc<Indicator>,
    /// The new-warning marker.
    pub warning: gtk4::Button,
    /// The indicator, the status line and the marker.
    pub status_bar: gtk4::Box,
}

impl Chrome {
    /// The window of `program` with its menu bar and actions; `run` runs a
    /// command from its action. [`Frame::new`] inks the icons.
    pub fn build(app: &gtk4::Application, program: Program, run: Rc<dyn Fn(CommandId)>) -> Chrome {
        let title = match program {
            Program::Send => Text::SendTitle,
            Program::Receive => Text::ReceiveTitle,
        };
        let window = gtk4::ApplicationWindow::builder()
            .application(app)
            .title(catalog::text(title))
            .icon_name(icon_name(program))
            .default_width(900)
            .default_height(640)
            .build();
        window.add_css_class("qconvoy");
        let bar = gtk4::PopoverMenuBar::from_model(Some(&menus::menubar(program)));
        let focus = BarFocus::track(&window, &bar);
        let actions = Actions::new(program, &window, focus.returning(run));
        let icons = Rc::new(Icons::default());
        let profile_names = gtk4::StringList::new(&[]);
        let profiles = gtk4::DropDown::new(Some(profile_names.clone()), gtk4::Expression::NONE);
        // A read-only field, as on Win32: Tab reaches it and its text can be
        // selected and copied.
        let fingerprint = gtk4::Entry::new();
        fingerprint.set_editable(false);
        fingerprint.set_hexpand(true);
        describe(&fingerprint, Control::Part(Part::Fingerprint));
        // The Label role, with no accessible label of its own: its name is
        // its text, so each change reaches AT-SPI as a name change. GTK 4.14
        // exposes a Status-role label with an empty name.
        let status = gtk4::Label::builder()
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .build();
        status.update_property(&[gtk4::accessible::Property::Description(
            labels::label(Control::Part(Part::Status)).hint,
        )]);
        let warning = gtk4::Button::with_label(catalog::NEW_WARNING);
        warning.set_tooltip_text(Some(catalog::NEW_WARNING_HINT));
        warning.set_visible(false);
        warning.add_css_class("flat");
        let indicator = Rc::new(Indicator::new(program));
        let status_bar = row(&[
            indicator.dot.upcast_ref(),
            indicator.word.upcast_ref(),
            status.upcast_ref(),
            warning.upcast_ref(),
        ]);
        Chrome {
            window,
            actions,
            icons,
            bar,
            profiles,
            profile_names,
            fingerprint,
            status,
            indicator,
            warning,
            status_bar,
        }
    }

    /// Puts the menu bar over `body`, with the window margins, as the
    /// window's content.
    pub fn set_body(&self, body: &gtk4::Box) {
        for side in [
            gtk4::Widget::set_margin_start,
            gtk4::Widget::set_margin_end,
            gtk4::Widget::set_margin_bottom,
            gtk4::Widget::set_margin_top,
        ] {
            side(body.upcast_ref(), crate::widgets::GROUP);
        }
        body.append(&self.status_bar);
        let top = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        top.append(&self.bar);
        top.append(body);
        self.window.set_child(Some(&top));
    }
}

/// The control focused before F10 or a mnemonic moved the focus to the
/// menu bar, which GTK leaves on the bar after Escape and after an item
/// runs.
#[derive(Clone)]
struct BarFocus {
    before: Rc<RefCell<glib::WeakRef<gtk4::Widget>>>,
    /// The bar menus shown, each counted until the main-loop turn after
    /// it hides, which runs the chosen item's action.
    menus: Rc<Cell<u32>>,
    window: glib::WeakRef<gtk4::ApplicationWindow>,
    bar: glib::WeakRef<gtk4::PopoverMenuBar>,
}

impl BarFocus {
    /// Records each focus change outside `bar` and whether a bar menu is
    /// shown, and binds Escape on the bar with no menu open to return the
    /// focus.
    fn track(window: &gtk4::ApplicationWindow, bar: &gtk4::PopoverMenuBar) -> BarFocus {
        let focus = BarFocus {
            before: Rc::default(),
            menus: Rc::default(),
            window: window.downgrade(),
            bar: bar.downgrade(),
        };
        let seen = focus.clone();
        window.connect_focus_widget_notify(move |w| {
            if let Some(f) = gtk4::prelude::GtkWindowExt::focus(w)
                && !seen.in_bar(&f)
            {
                seen.before.borrow().set(Some(&f));
            }
        });
        for popover in popovers(bar.upcast_ref()) {
            let shown = Rc::clone(&focus.menus);
            popover.connect_show(move |_| shown.set(shown.get().saturating_add(1)));
            let shown = Rc::clone(&focus.menus);
            popover.connect_hide(move |_| {
                let shown = Rc::clone(&shown);
                glib::idle_add_local_once(move || shown.set(shown.get().saturating_sub(1)));
            });
        }
        let keys = gtk4::EventControllerKey::new();
        let back = focus.clone();
        keys.connect_key_pressed(move |_, key, _, state| {
            use gtk4::gdk::ModifierType as M;
            let held = state & (M::SHIFT_MASK | M::CONTROL_MASK | M::ALT_MASK);
            if key == gtk4::gdk::Key::Escape && held.is_empty() && back.restore() {
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        bar.add_controller(keys);
        focus
    }

    fn in_bar(&self, w: &gtk4::Widget) -> bool {
        self.bar.upgrade().is_some_and(|bar| w.is_ancestor(&bar))
    }

    /// True when the window's focus is on the menu bar or in its menus.
    fn on_bar(&self) -> bool {
        self.window
            .upgrade()
            .and_then(|w| gtk4::prelude::GtkWindowExt::focus(&w))
            .is_some_and(|f| self.in_bar(&f))
    }

    /// Focuses the control recorded before the bar; false when it is gone
    /// or refuses the focus.
    fn restore(&self) -> bool {
        self.before
            .borrow()
            .upgrade()
            .is_some_and(|w| w.grab_focus())
    }

    /// `run`, with the focus returned when a bar menu item runs: first, so
    /// Edit commands reach that control, and again once the closing menu
    /// has moved it back to the bar. An accelerator runs `run` alone, even
    /// while a bar item holds the focus.
    fn returning(&self, run: Rc<dyn Fn(CommandId)>) -> Rc<dyn Fn(CommandId)> {
        let focus = self.clone();
        Rc::new(move |id| {
            if focus.menus.get() == 0 {
                run(id);
                return;
            }
            focus.restore();
            run(id);
            let after = focus.clone();
            glib::idle_add_local_once(move || {
                if after.on_bar() {
                    after.restore();
                }
            });
        })
    }
}

/// The popovers under `w`: the bar's menus.
fn popovers(w: &gtk4::Widget) -> Vec<gtk4::Popover> {
    let mut out = Vec::new();
    let mut child = w.first_child();
    while let Some(c) = child {
        match c.downcast_ref::<gtk4::Popover>() {
            Some(p) => out.push(p.clone()),
            None => out.extend(popovers(&c)),
        }
        child = c.next_sibling();
    }
    out
}
