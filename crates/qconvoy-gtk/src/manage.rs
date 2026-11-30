//! File > Manage Profiles: the profile list with Rename, Delete, Export and
//! Import, each run by the controller's `manage_profile` on the selected
//! list row. Each button's enabled state comes from the controller's
//! `manage_state`; the list follows `set_profiles` while the dialog is open.
//! A dialog a button opens (a name, a confirmation, a chooser) is owned by
//! this one.

use std::cell::Cell;
use std::rc::Rc;

use gtk4::glib;
use gtk4::prelude::*;
use qconvoy_app::catalog;
use qconvoy_app::keymap::CommandId;

use crate::dialogs::{button, content, window};
use crate::frame::{Frame, FrameController};

/// The buttons, in order.
const BUTTONS: [(CommandId, &str); 4] = [
    (CommandId::RenameProfile, catalog::MANAGE_RENAME),
    (CommandId::DeleteProfile, catalog::MANAGE_DELETE),
    (CommandId::ExportProfile, catalog::MANAGE_EXPORT),
    (CommandId::ImportProfile, catalog::MANAGE_IMPORT),
];

/// The open dialog.
pub struct Manage {
    /// The dialog window, owner of the dialogs its buttons open.
    pub window: gtk4::Window,
    names: gtk4::StringList,
    selection: gtk4::SingleSelection,
    buttons: Vec<(CommandId, gtk4::Button)>,
    refresh_due: Rc<Cell<bool>>,
}

impl Manage {
    fn index(&self) -> Option<usize> {
        let at = self.selection.selected();
        (at != gtk4::INVALID_LIST_POSITION)
            .then(|| usize::try_from(at).ok())
            .flatten()
    }
}

/// Opens the dialog, or raises it when open.
pub fn open<C: FrameController>(frame: &Rc<Frame<C>>) {
    if let Some(m) = frame.manage.borrow().as_ref() {
        m.window.present();
        return;
    }
    let w = window(&frame.window, catalog::MANAGE_TITLE);
    w.set_resizable(true);
    w.set_default_size(420, 360);
    let body = content();
    let names = gtk4::StringList::new(&[]);
    let selection = gtk4::SingleSelection::new(Some(names.clone()));
    let factory = gtk4::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(item) = item.downcast_ref::<gtk4::ListItem>() else {
            return;
        };
        let label = gtk4::Label::new(None);
        label.set_xalign(0.0);
        label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        item.set_child(Some(&label));
        let text = item
            .property_expression("item")
            .chain_property::<gtk4::StringObject>("string");
        text.bind(&label, "label", gtk4::Widget::NONE);
        text.bind(&label, "tooltip-text", gtk4::Widget::NONE);
    });
    let list = gtk4::ListView::new(Some(selection.clone()), Some(factory));
    list.update_property(&[gtk4::accessible::Property::Label(catalog::MANAGE_TITLE)]);
    let scroll = gtk4::ScrolledWindow::new();
    scroll.set_child(Some(&list));
    scroll.set_vexpand(true);
    body.append(&scroll);
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, crate::widgets::UNIT);
    row.set_margin_top(crate::widgets::GROUP - crate::widgets::UNIT);
    let mut buttons = Vec::new();
    for (id, text) in BUTTONS {
        let b = button(text);
        row.append(&b);
        let weak = Rc::downgrade(frame);
        b.connect_clicked(move |_| {
            let Some(f) = weak.upgrade() else { return };
            let index = f.manage.borrow().as_ref().and_then(Manage::index);
            f.shell.with("manage-profile", |c| {
                c.manage_profile(index.unwrap_or(usize::MAX), id);
            });
        });
        buttons.push((id, b));
    }
    let spacer = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    row.append(&spacer);
    let close = button(catalog::CLOSE);
    row.append(&close);
    w.set_default_widget(Some(&close));
    body.append(&row);
    w.set_child(Some(&body));
    let shown = w.clone();
    close.connect_clicked(move |_| shown.close());
    let weak = Rc::downgrade(frame);
    w.connect_close_request(move |_| {
        if let Some(f) = weak.upgrade() {
            f.manage.borrow_mut().take();
        }
        glib::Propagation::Proceed
    });
    let weak = Rc::downgrade(frame);
    selection.connect_selected_notify(move |_| {
        if let Some(f) = weak.upgrade() {
            refresh(&f);
        }
    });
    *frame.manage.borrow_mut() = Some(Manage {
        window: w.clone(),
        names,
        selection,
        buttons,
        refresh_due: Rc::new(Cell::new(false)),
    });
    names_changed(frame);
    refresh(frame);
    w.present();
    list.grab_focus();
}

/// Shows the frame's profile names in an open dialog; the selection keeps
/// its row, or the last row.
pub fn names_changed<C: FrameController>(frame: &Rc<Frame<C>>) {
    let manage = frame.manage.borrow();
    let Some(m) = manage.as_ref() else { return };
    let at = m.selection.selected();
    let names = frame.names.borrow();
    let shown: Vec<&str> = names.iter().map(String::as_str).collect();
    m.names.splice(0, m.names.n_items(), &shown);
    let last = m.names.n_items().saturating_sub(1);
    if m.names.n_items() > 0 {
        m.selection
            .set_selected(if at == gtk4::INVALID_LIST_POSITION {
                0
            } else {
                at.min(last)
            });
    }
    drop(names);
    drop(manage);
    schedule_refresh(frame);
}

/// Renders each button's state from a later main-loop turn: the controller
/// is borrowed while it renders.
pub fn schedule_refresh<C: FrameController>(frame: &Rc<Frame<C>>) {
    let manage = frame.manage.borrow();
    let Some(m) = manage.as_ref() else { return };
    if m.refresh_due.replace(true) {
        return;
    }
    let due = Rc::clone(&m.refresh_due);
    let weak = Rc::downgrade(frame);
    glib::idle_add_local_once(move || {
        due.set(false);
        if let Some(f) = weak.upgrade() {
            refresh(&f);
        }
    });
}

/// Renders each button's enabled state and disabled reason from the
/// controller; retries from a later turn while the controller is borrowed.
pub fn refresh<C: FrameController>(frame: &Rc<Frame<C>>) {
    let manage = frame.manage.borrow();
    let Some(m) = manage.as_ref() else { return };
    let index = m.index();
    let mut states = Vec::new();
    let ran = frame.shell.with("manage-state", |c| {
        states = BUTTONS
            .iter()
            .map(|(id, _)| c.manage_state(*id, index))
            .collect();
    });
    drop(manage);
    if !ran {
        schedule_refresh(frame);
        return;
    }
    let manage = frame.manage.borrow();
    let Some(m) = manage.as_ref() else { return };
    for ((_, b), state) in m.buttons.iter().zip(states) {
        let reason = state.err().map(catalog::reason);
        if reason.is_some() {
            crate::focus::leave(&m.window, b);
        }
        b.set_sensitive(reason.is_none());
        b.set_tooltip_text(reason);
        b.update_property(&[gtk4::accessible::Property::Description(
            reason.unwrap_or(""),
        )]);
    }
}
