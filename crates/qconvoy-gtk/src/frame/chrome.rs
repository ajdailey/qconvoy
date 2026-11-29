//! The window chrome both programs share: menu bar, actions, profile
//! switcher, fingerprint and status bar.

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::glib;
use gtk4::prelude::*;
use qconvoy_app::catalog::{self, Text};
use qconvoy_app::keymap::{CommandId, Program};
use qconvoy_app::labels::{self, Control, Part};

use super::icon_name;
use crate::icons::Icons;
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
    pub fingerprint: gtk4::Label,
    /// The status line.
    pub status: gtk4::Label,
    /// The new-warning marker.
    pub warning: gtk4::Button,
    /// The status line and the marker.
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
        let actions = Actions::new(program, &window, run);
        let icons = Rc::new(Icons::default());
        let bar = gtk4::PopoverMenuBar::from_model(Some(&menus::menubar(program)));
        escape_leaves_the_bar(&window, &bar);
        let profile_names = gtk4::StringList::new(&[]);
        let profiles = gtk4::DropDown::new(Some(profile_names.clone()), gtk4::Expression::NONE);
        let fingerprint = gtk4::Label::new(None);
        fingerprint.set_xalign(0.0);
        fingerprint.set_selectable(true);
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
        let status_bar = row(&[status.upcast_ref(), warning.upcast_ref()]);
        Chrome {
            window,
            actions,
            icons,
            bar,
            profiles,
            profile_names,
            fingerprint,
            status,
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
            side(body.upcast_ref(), 10);
        }
        body.append(&self.status_bar);
        let top = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        top.append(&self.bar);
        top.append(body);
        self.window.set_child(Some(&top));
    }
}

/// Escape on the menu bar, with no menu open, returns the focus to the
/// control focused before F10 or a mnemonic moved it to the bar; GTK leaves
/// it on the bar.
fn escape_leaves_the_bar(window: &gtk4::ApplicationWindow, bar: &gtk4::PopoverMenuBar) {
    let before: Rc<RefCell<glib::WeakRef<gtk4::Widget>>> = Rc::default();
    let seen = Rc::clone(&before);
    let bar_ref = bar.downgrade();
    window.connect_focus_widget_notify(move |w| {
        let (Some(focus), Some(bar)) = (gtk4::prelude::GtkWindowExt::focus(w), bar_ref.upgrade())
        else {
            return;
        };
        if !focus.is_ancestor(&bar) {
            seen.borrow().set(Some(&focus));
        }
    });
    let keys = gtk4::EventControllerKey::new();
    keys.connect_key_pressed(move |_, key, _, state| {
        use gtk4::gdk::ModifierType as M;
        let held = state & (M::SHIFT_MASK | M::CONTROL_MASK | M::ALT_MASK);
        if key != gtk4::gdk::Key::Escape || !held.is_empty() {
            return glib::Propagation::Proceed;
        }
        match before.borrow().upgrade() {
            Some(w) if w.grab_focus() => glib::Propagation::Stop,
            _ => glib::Propagation::Proceed,
        }
    });
    bar.add_controller(keys);
}
