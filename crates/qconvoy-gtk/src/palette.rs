//! View > Command Palette over a `GtkListView`. GTK 4.14 builds and binds
//! a row for up to about 200 entries on each fill, visible or not
//! (measured: 205 binds over 301 entries), so a bind does no work a hover
//! can do later.

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{gdk, gio, glib};
use qconvoy_app::catalog;
use qconvoy_app::palette::{self, Entry, Target};

use crate::dialogs::content;

/// The longest Keys column, in characters; longer keys are cut with their
/// full text as tooltip.
const KEYS_MAX: usize = 24;

fn entry_of(o: &glib::Object) -> Option<Entry> {
    o.downcast_ref::<glib::BoxedAnyObject>()
        .map(|b| b.borrow::<Entry>().clone())
}

fn row_factory(keys_chars: i32) -> gtk4::SignalListItemFactory {
    let factory = gtk4::SignalListItemFactory::new();
    factory.connect_setup(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk4::ListItem>() else {
            return;
        };
        let line = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
        let name = gtk4::Label::new(None);
        name.set_xalign(0.0);
        name.set_hexpand(true);
        let group = gtk4::Label::new(None);
        group.add_css_class("dim-label");
        let keys = gtk4::Label::new(None);
        keys.set_xalign(1.0);
        keys.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        keys.set_width_chars(keys_chars);
        keys.set_max_width_chars(keys_chars);
        line.append(&name);
        line.append(&group);
        line.append(&keys);
        // Tooltips come from the bound entry on hover: setting them in each
        // bind took two thirds of a fill under X11 (measured under Xvfb;
        // no cost under Wayland). A keys tooltip that declines falls
        // through to the row's.
        let bound = item.downgrade();
        keys.set_has_tooltip(true);
        keys.connect_query_tooltip(move |label, _, _, _, tip| {
            let full = bound
                .upgrade()
                .and_then(|i| i.item())
                .as_ref()
                .and_then(entry_of);
            match full.and_then(|e| e.keys) {
                Some(k) if label.layout().is_ellipsized() => {
                    tip.set_text(Some(&k));
                    true
                }
                _ => false,
            }
        });
        let bound = item.downgrade();
        line.set_has_tooltip(true);
        line.connect_query_tooltip(move |_, _, _, _, tip| {
            let entry = bound
                .upgrade()
                .and_then(|i| i.item())
                .as_ref()
                .and_then(entry_of);
            match entry.and_then(|e| e.enabled.err()) {
                Some(reason) => {
                    tip.set_text(Some(catalog::reason(reason)));
                    true
                }
                None => false,
            }
        });
        item.set_child(Some(&line));
    });
    factory.connect_bind(|_, item| {
        let Some(item) = item.downcast_ref::<gtk4::ListItem>() else {
            return;
        };
        let (Some(e), Some(line)) = (
            item.item().as_ref().and_then(entry_of),
            item.child().and_downcast::<gtk4::Box>(),
        ) else {
            return;
        };
        let labels: Vec<gtk4::Label> =
            std::iter::successors(line.first_child(), |w| w.next_sibling())
                .filter_map(|w| w.downcast::<gtk4::Label>().ok())
                .collect();
        if let [name, group, keys] = labels.as_slice() {
            name.set_text(&e.name);
            group.set_text(&e.group);
            keys.set_text(e.keys.as_deref().unwrap_or(""));
        }
        // A screen reader reads the list item's widget: it takes the name,
        // the disabled reason as description and the disabled state. The
        // state goes on from the next main-loop turn: set during the bind,
        // GTK 4.14 fails assertions and the process ends (measured). A later
        // bind's turn runs after an earlier one's, so the last bind wins.
        item.set_accessible_label(&e.name);
        let reason = e.enabled.err().map(catalog::reason);
        item.set_accessible_description(reason.unwrap_or(""));
        let disabled = reason.is_some();
        let bound = line.downgrade();
        glib::idle_add_local_once(move || {
            if let Some(row) = bound.upgrade().and_then(|l| l.parent()) {
                row.update_state(&[gtk4::accessible::State::Disabled(disabled)]);
            }
        });
        if disabled {
            line.add_css_class("dim-label");
        } else {
            line.remove_css_class("dim-label");
        }
    });
    factory
}

/// Opens View > Command Palette. `entries` lists the entries now; `run`
/// runs an enabled one, after the palette closes.
pub fn command_palette(
    owner: &gtk4::Window,
    entries: Rc<dyn Fn() -> Vec<Entry>>,
    run: Rc<dyn Fn(Target)>,
) {
    let w = crate::dialogs::window(owner, catalog::PALETTE_TITLE);
    w.set_default_size(560, 420);
    w.set_resizable(true);
    let body = content();
    let field = crate::dialogs::search_field(&w);
    field.set_placeholder_text(Some(catalog::PALETTE_PROMPT));
    field.update_property(&[gtk4::accessible::Property::Label(catalog::PALETTE_TITLE)]);
    body.append(&field);
    let first = entries();
    let keys_chars = first
        .iter()
        .filter_map(|e| e.keys.as_ref())
        .map(|k| k.chars().count())
        .max()
        .unwrap_or(0)
        .min(KEYS_MAX);
    let store = gio::ListStore::new::<glib::BoxedAnyObject>();
    let selection = gtk4::SingleSelection::new(Some(store.clone()));
    let list = gtk4::ListView::new(
        Some(selection.clone()),
        Some(row_factory(i32::try_from(keys_chars).unwrap_or(0))),
    );
    let scroll = gtk4::ScrolledWindow::new();
    scroll.set_child(Some(&list));
    scroll.set_vexpand(true);
    body.append(&scroll);
    w.set_child(Some(&body));
    let fill = {
        let store = store.clone();
        let selection = selection.clone();
        move |found: Vec<Entry>| {
            let objects: Vec<glib::BoxedAnyObject> =
                found.into_iter().map(glib::BoxedAnyObject::new).collect();
            store.splice(0, store.n_items(), &objects);
            selection.set_selected(0);
        }
    };
    fill(palette::filter(&first, ""));
    let refill = fill.clone();
    field.connect_search_changed(move |e| refill(palette::filter(&entries(), &e.text())));
    let choose = {
        let w = w.clone();
        let store = store.clone();
        Rc::new(move |at: u32| {
            let entry = store.item(at).as_ref().and_then(entry_of);
            if let Some(e) = entry.filter(|e| e.enabled.is_ok()) {
                w.close();
                let run = Rc::clone(&run);
                glib::idle_add_local_once(move || run(e.target));
            }
        })
    };
    let on_row = Rc::clone(&choose);
    list.connect_activate(move |_, at| on_row(at));
    let on_enter = Rc::clone(&choose);
    let selected = selection.clone();
    field.connect_activate(move |_| on_enter(selected.selected()));
    // Up and Down in the field move the selection.
    let keys_ctl = gtk4::EventControllerKey::new();
    let moved = selection.clone();
    let shown = list.clone();
    keys_ctl.connect_key_pressed(move |_, key, _, _| {
        let n = moved.n_items();
        let at = moved.selected();
        let next = match key {
            gdk::Key::Down if at.saturating_add(1) < n => at.saturating_add(1),
            gdk::Key::Up => at.saturating_sub(1),
            gdk::Key::Down => at,
            _ => return glib::Propagation::Proceed,
        };
        if n > 0 {
            moved.set_selected(next);
            shown.scroll_to(next, gtk4::ListScrollFlags::NONE, None);
        }
        glib::Propagation::Stop
    });
    field.add_controller(keys_ctl);
    w.present();
    field.grab_focus();
}
