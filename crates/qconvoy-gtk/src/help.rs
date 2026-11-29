//! Help > Show Log and Help > Keyboard Shortcuts.

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::glib;
use gtk4::prelude::*;
use qconvoy_app::catalog;
use qconvoy_app::keymap::{self, KeyForm, Program};

use crate::dialogs::{button, buttons, content, search_field};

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
    let filter = search_field(&w);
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
