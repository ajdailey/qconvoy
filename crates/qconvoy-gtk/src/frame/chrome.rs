//! The window chrome both programs share: menu bar, actions, profile
//! switcher, fingerprint and status bar.

use std::rc::Rc;

use gtk4::prelude::*;
use qconvoy_app::catalog::{self, Text};
use qconvoy_app::keymap::{CommandId, Program};
use qconvoy_app::labels::{Control, Part};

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
        let profile_names = gtk4::StringList::new(&[]);
        let profiles = gtk4::DropDown::new(Some(profile_names.clone()), gtk4::Expression::NONE);
        let fingerprint = gtk4::Label::new(None);
        fingerprint.set_xalign(0.0);
        fingerprint.set_selectable(true);
        describe(&fingerprint, Control::Part(Part::Fingerprint));
        let status = gtk4::Label::builder()
            .accessible_role(gtk4::AccessibleRole::Status)
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk4::pango::EllipsizeMode::End)
            .build();
        describe(&status, Control::Part(Part::Status));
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
