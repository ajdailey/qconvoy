//! Help > Show Log, Help > Keyboard Shortcuts and View > Command Palette.

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{gdk, glib};
use qconvoy_app::catalog;
use qconvoy_app::keymap::{self, KeyForm, Program};
use qconvoy_app::palette::{self, Entry, Target};

use crate::dialogs::{button, buttons, content};

fn plain_window(owner: &gtk4::Window, title: &str, width: i32, height: i32) -> gtk4::Window {
    let w = crate::dialogs::window(owner, title);
    w.set_modal(false);
    w.set_resizable(true);
    w.set_default_size(width, height);
    w
}

/// The Show Log window over the logger's ring, refreshed while open.
#[derive(Default)]
pub struct LogWindow {
    open: RefCell<Option<(gtk4::Window, gtk4::TextView)>>,
}

impl LogWindow {
    /// Opens the window, or raises it when open.
    pub fn show(self: &Rc<Self>, owner: &gtk4::Window) {
        if let Some((w, _)) = self.open.borrow().as_ref() {
            w.present();
            return;
        }
        let w = plain_window(owner, catalog::LOG_TITLE, 900, 480);
        let body = content();
        let view = gtk4::TextView::new();
        view.set_editable(false);
        view.set_monospace(true);
        view.set_wrap_mode(gtk4::WrapMode::None);
        let scroll = gtk4::ScrolledWindow::new();
        scroll.set_child(Some(&view));
        scroll.set_vexpand(true);
        body.append(&scroll);
        let copy = button(catalog::DIALOG_COPY);
        let close = button(catalog::CLOSE);
        body.append(&buttons(&w, &[&copy, &close]));
        w.set_child(Some(&body));
        let shown = view.clone();
        copy.connect_clicked(move |b| {
            let buf = shown.buffer();
            b.clipboard()
                .set_text(&buf.text(&buf.start_iter(), &buf.end_iter(), false));
        });
        let shown = w.clone();
        close.connect_clicked(move |_| shown.close());
        let me = Rc::downgrade(self);
        w.connect_close_request(move |_| {
            if let Some(me) = me.upgrade() {
                me.open.borrow_mut().take();
            }
            glib::Propagation::Proceed
        });
        *self.open.borrow_mut() = Some((w.clone(), view));
        self.refresh();
        w.present();
        close.grab_focus();
    }

    /// Shows the ring's current lines when the window is open.
    pub fn refresh(&self) {
        let Some((_, view)) = self.open.borrow().clone() else {
            return;
        };
        let lines = qconvoy_app::logs::get()
            .map(|l| l.lines())
            .unwrap_or_default();
        let buf = view.buffer();
        buf.set_text(&lines.join("\n"));
        let end = buf.end_iter();
        view.scroll_to_iter(&mut end.clone(), 0.0, false, 0.0, 1.0);
    }

    /// Closes the window.
    pub fn close(&self) {
        let open = self.open.borrow_mut().take();
        if let Some((w, _)) = open {
            w.close();
        }
    }
}

/// One row of Keyboard Shortcuts: command, menu path, keys.
pub fn shortcut_rows(program: Program) -> Vec<[String; 3]> {
    keymap::commands(program)
        .iter()
        .map(|c| {
            [
                keymap::display(c.label()),
                catalog::menu_path(c.menu),
                c.keys_for(KeyForm::Gtk)
                    .map(|k| k.text(KeyForm::Gtk))
                    .unwrap_or_default(),
            ]
        })
        .collect()
}

fn cell(text: &str, group: &gtk4::SizeGroup) -> gtk4::Label {
    let l = gtk4::Label::new(Some(text));
    l.set_xalign(0.0);
    group.add_widget(&l);
    l
}

/// Opens Help > Keyboard Shortcuts: every command, its menu path and keys,
/// a filter field and Copy of the rows shown.
pub fn shortcuts(owner: &gtk4::Window, program: Program) {
    let w = plain_window(owner, catalog::SHORTCUTS_TITLE, 640, 560);
    let body = content();
    let filter = gtk4::SearchEntry::new();
    filter.set_placeholder_text(Some(catalog::FILTER));
    filter.update_property(&[gtk4::accessible::Property::Label(catalog::FILTER)]);
    body.append(&filter);
    let list = gtk4::ListBox::new();
    list.set_selection_mode(gtk4::SelectionMode::None);
    let groups = [0, 1, 2].map(|_| gtk4::SizeGroup::new(gtk4::SizeGroupMode::Horizontal));
    let heading = gtk4::Box::new(gtk4::Orientation::Horizontal, 18);
    for (text, g) in [
        catalog::COLUMN_COMMAND,
        catalog::COLUMN_MENU,
        catalog::COLUMN_KEYS,
    ]
    .iter()
    .zip(&groups)
    {
        let l = cell(text, g);
        l.add_css_class("heading");
        heading.append(&l);
    }
    body.append(&heading);
    let rows = shortcut_rows(program);
    for r in &rows {
        let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 18);
        for (text, g) in r.iter().zip(&groups) {
            row.append(&cell(text, g));
        }
        list.append(&row);
    }
    let query = Rc::new(RefCell::new(String::new()));
    let shown_rows = rows.clone();
    let q = Rc::clone(&query);
    list.set_filter_func(move |row| {
        let q = q.borrow();
        let i = usize::try_from(row.index()).unwrap_or(usize::MAX);
        shown_rows
            .get(i)
            .is_some_and(|r| q.is_empty() || r.join(" ").to_lowercase().contains(q.as_str()))
    });
    let shown = list.clone();
    let q = Rc::clone(&query);
    filter.connect_search_changed(move |e| {
        *q.borrow_mut() = e.text().to_lowercase();
        shown.invalidate_filter();
    });
    let scroll = gtk4::ScrolledWindow::new();
    scroll.set_child(Some(&list));
    scroll.set_vexpand(true);
    body.append(&scroll);
    let copy = button(catalog::DIALOG_COPY);
    let close = button(catalog::CLOSE);
    body.append(&buttons(&w, &[&copy, &close]));
    w.set_child(Some(&body));
    copy.connect_clicked(move |b| {
        let q = query.borrow();
        let text: Vec<String> = rows
            .iter()
            .filter(|r| q.is_empty() || r.join(" ").to_lowercase().contains(q.as_str()))
            .map(|r| r.join("\t"))
            .collect();
        b.clipboard().set_text(&text.join("\n"));
    });
    let shown = w.clone();
    close.connect_clicked(move |_| shown.close());
    w.present();
    filter.grab_focus();
}

fn palette_row(e: &Entry, keys: &gtk4::SizeGroup) -> gtk4::ListBoxRow {
    let row = gtk4::ListBoxRow::new();
    let line = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
    let name = gtk4::Label::new(Some(&e.name));
    name.set_xalign(0.0);
    name.set_hexpand(true);
    let group = gtk4::Label::new(Some(&e.group));
    group.add_css_class("dim-label");
    let k = gtk4::Label::new(e.keys.as_deref());
    k.set_xalign(1.0);
    k.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    k.set_max_width_chars(24);
    if let Some(full) = &e.keys {
        k.set_tooltip_text(Some(full));
    }
    keys.add_widget(&k);
    line.append(&name);
    line.append(&group);
    line.append(&k);
    row.set_child(Some(&line));
    row.update_property(&[gtk4::accessible::Property::Label(&e.name)]);
    if let Err(reason) = e.enabled {
        line.add_css_class("dim-label");
        row.set_tooltip_text(Some(catalog::reason(reason)));
    }
    row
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
    let field = gtk4::SearchEntry::new();
    field.set_placeholder_text(Some(catalog::PALETTE_PROMPT));
    field.update_property(&[gtk4::accessible::Property::Label(catalog::PALETTE_TITLE)]);
    body.append(&field);
    let list = gtk4::ListBox::new();
    list.set_selection_mode(gtk4::SelectionMode::Browse);
    let scroll = gtk4::ScrolledWindow::new();
    scroll.set_child(Some(&list));
    scroll.set_vexpand(true);
    body.append(&scroll);
    w.set_child(Some(&body));
    let shown: Rc<RefCell<Vec<Entry>>> = Rc::new(RefCell::new(Vec::new()));
    let keys = gtk4::SizeGroup::new(gtk4::SizeGroupMode::Horizontal);
    let fill = {
        let list = list.clone();
        let shown = Rc::clone(&shown);
        move |query: &str| {
            while let Some(row) = list.row_at_index(0) {
                list.remove(&row);
            }
            let found = palette::filter(&entries(), query);
            for e in &found {
                list.append(&palette_row(e, &keys));
            }
            list.select_row(list.row_at_index(0).as_ref());
            *shown.borrow_mut() = found;
        }
    };
    fill("");
    let refill = Rc::new(fill);
    let on_change = Rc::clone(&refill);
    field.connect_search_changed(move |e| on_change(&e.text()));
    let choose = {
        let w = w.clone();
        let shown = Rc::clone(&shown);
        Rc::new(move |index: i32| {
            let entry = usize::try_from(index)
                .ok()
                .and_then(|i| shown.borrow().get(i).cloned());
            if let Some(e) = entry.filter(|e| e.enabled.is_ok()) {
                w.close();
                let run = Rc::clone(&run);
                glib::idle_add_local_once(move || run(e.target));
            }
        })
    };
    let on_row = Rc::clone(&choose);
    list.connect_row_activated(move |_, row| on_row(row.index()));
    let on_enter = Rc::clone(&choose);
    let selected = list.clone();
    field.connect_activate(move |_| {
        if let Some(row) = selected.selected_row() {
            on_enter(row.index());
        }
    });
    // Up and Down in the field move the selection.
    let keys_ctl = gtk4::EventControllerKey::new();
    let moved = list.clone();
    keys_ctl.connect_key_pressed(move |_, key, _, _| {
        let step = match key {
            gdk::Key::Down => 1,
            gdk::Key::Up => -1,
            _ => return glib::Propagation::Proceed,
        };
        let at = moved.selected_row().map_or(0, |r| r.index());
        if let Some(row) = moved.row_at_index(at.saturating_add(step).max(0)) {
            moved.select_row(Some(&row));
        }
        glib::Propagation::Stop
    });
    field.add_controller(keys_ctl);
    w.present();
    field.grab_focus();
}
