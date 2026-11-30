//! Dialogs: the one window helper every dialog is built on, and the
//! controller's `Ask` dialogs.
//!
//! [`window`] gives a dialog the program icon, makes it modal and transient
//! for its owner, and closes it on Escape; GTK returns focus to the owner's
//! focused control when it closes. A dialog opened from another dialog is
//! owned by that dialog, so it stays above it and takes input. Each dialog
//! answers once: closing it answers `Canceled`. File choosers are GTK's
//! `FileDialog`, which runs asynchronously and confirms a replacement.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{gio, glib};
use qconvoy_app::catalog;
use qconvoy_app::labels::{self, Control, Part};
use qconvoy_app::view::{Answer, Ask, AskId, FileKind, Secret};
use zeroize::Zeroizing;

use crate::menus::mnemonic_label;

/// A search field for window `w`. A search entry takes Escape for its own
/// stop-search signal, so the window's Escape shortcut never sees it; the
/// field closes `w` on that signal instead.
pub fn search_field(w: &gtk4::Window) -> gtk4::SearchEntry {
    let field = gtk4::SearchEntry::new();
    let shown = w.clone();
    field.connect_stop_search(move |_| shown.close());
    field
}

/// Where a dialog's answer goes.
pub type Respond = Rc<dyn Fn(AskId, Answer)>;

/// A modal dialog window owned by `owner`, with its icon and Escape to
/// close.
pub fn window(owner: &impl IsA<gtk4::Window>, title: &str) -> gtk4::Window {
    let w = gtk4::Window::builder()
        .title(title)
        .modal(true)
        .transient_for(owner)
        .destroy_with_parent(true)
        .resizable(false)
        .build();
    if let Some(icon) = owner.as_ref().icon_name() {
        w.set_icon_name(Some(&icon));
    }
    w.add_css_class("qconvoy");
    let keys = gtk4::ShortcutController::new();
    keys.add_shortcut(gtk4::Shortcut::new(
        gtk4::ShortcutTrigger::parse_string("Escape"),
        Some(gtk4::NamedAction::new("window.close")),
    ));
    w.add_controller(keys);
    w
}

/// A button with a mnemonic label from the catalog's `&` form.
pub fn button(label: &str) -> gtk4::Button {
    gtk4::Button::with_mnemonic(&mnemonic_label(label))
}

/// A vertical box with the dialog's margins, its rows a unit apart.
pub fn content() -> gtk4::Box {
    let b = gtk4::Box::new(gtk4::Orientation::Vertical, crate::widgets::UNIT);
    for side in [
        gtk4::Widget::set_margin_top,
        gtk4::Widget::set_margin_bottom,
        gtk4::Widget::set_margin_start,
        gtk4::Widget::set_margin_end,
    ] {
        side(b.upcast_ref(), crate::widgets::GROUP);
    }
    b
}

/// The dialog's button row: right-aligned, a group's space below the
/// content, the default (affirmative) button last.
pub fn buttons(w: &gtk4::Window, list: &[&gtk4::Button]) -> gtk4::Box {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, crate::widgets::UNIT);
    row.set_halign(gtk4::Align::End);
    row.set_margin_top(crate::widgets::GROUP - crate::widgets::UNIT);
    for b in list {
        row.append(*b);
    }
    if let Some(last) = list.last() {
        w.set_default_widget(Some(*last));
    }
    row
}

/// Answers once: the first call wins, later ones (the close after a button)
/// do nothing.
pub fn once(respond: Respond, id: AskId) -> Rc<dyn Fn(Answer)> {
    let done = Rc::new(Cell::new(false));
    Rc::new(move |answer| {
        if !done.replace(true) {
            respond(id, answer);
        }
    })
}

/// Opens the dialog for `ask` over `owner`. `Ask::Update` is opened by
/// `crate::about::update`.
pub fn ask(owner: &gtk4::Window, id: AskId, ask: Ask, respond: Respond) {
    let answer = once(respond, id);
    match ask {
        Ask::Text {
            title,
            prompt,
            initial,
        } => text(owner, title, prompt, &initial, false, answer),
        Ask::Confirm { title, text } => confirm(owner, title, &text, answer),
        Ask::KeyText => text(
            owner,
            catalog::ENTER_KEY_TITLE,
            catalog::ENTER_KEY_PROMPT,
            "",
            true,
            answer,
        ),
        Ask::OpenFiles(kind) => choose(owner, kind, Pick::Many, answer),
        Ask::Open(kind) => {
            let pick = match kind {
                FileKind::SendFolder | FileKind::Directory => Pick::Folder,
                _ => Pick::One,
            };
            choose(owner, kind, pick, answer);
        }
        Ask::Save(kind) => choose(owner, kind, Pick::Save, answer),
        Ask::Update(_) => answer(Answer::Canceled),
    }
}

fn text(
    owner: &gtk4::Window,
    title: &str,
    prompt: &str,
    initial: &str,
    secret: bool,
    answer: Rc<dyn Fn(Answer)>,
) {
    let w = window(owner, title);
    let body = content();
    let label = gtk4::Label::new(Some(prompt));
    label.set_halign(gtk4::Align::Start);
    body.append(&label);
    let field: gtk4::Widget = if secret {
        let e = gtk4::PasswordEntry::new();
        e.set_show_peek_icon(false);
        e.set_activates_default(true);
        let l = labels::label(Control::Part(Part::KeyText));
        e.update_property(&[
            gtk4::accessible::Property::Label(l.name),
            gtk4::accessible::Property::Description(l.hint),
        ]);
        e.set_tooltip_text(Some(l.hint));
        e.upcast()
    } else {
        let e = gtk4::Entry::new();
        e.set_text(initial);
        e.set_activates_default(true);
        e.update_relation(&[gtk4::accessible::Relation::LabelledBy(
            &[label.upcast_ref()],
        )]);
        e.upcast()
    };
    field.set_width_request(360);
    body.append(&field);
    let cancel = button(catalog::CANCEL);
    let ok = button(catalog::OK);
    body.append(&buttons(&w, &[&cancel, &ok]));
    w.set_child(Some(&body));
    let on_ok = Rc::clone(&answer);
    let read = field.clone();
    let shown = w.clone();
    ok.connect_clicked(move |_| {
        let value = if let Some(e) = read.downcast_ref::<gtk4::PasswordEntry>() {
            let text = Zeroizing::new(e.text().to_string());
            e.set_text("");
            Answer::Secret(Secret(text))
        } else if let Some(e) = read.downcast_ref::<gtk4::Entry>() {
            Answer::Text(e.text().to_string())
        } else {
            Answer::Canceled
        };
        on_ok(value);
        shown.close();
    });
    close_cancels(&w, &cancel, answer);
    w.present();
    field.grab_focus();
}

fn confirm(owner: &gtk4::Window, title: &str, text: &str, answer: Rc<dyn Fn(Answer)>) {
    let w = window(owner, title);
    let body = content();
    let label = gtk4::Label::new(Some(text));
    label.set_wrap(true);
    label.set_max_width_chars(60);
    body.append(&label);
    let no = button(catalog::NO);
    let yes = button(catalog::YES);
    body.append(&buttons(&w, &[&no, &yes]));
    w.set_child(Some(&body));
    let on_yes = Rc::clone(&answer);
    let shown = w.clone();
    yes.connect_clicked(move |_| {
        on_yes(Answer::Yes);
        shown.close();
    });
    close_cancels(&w, &no, answer);
    w.present();
    yes.grab_focus();
}

/// `cancel` and closing the window answer `Canceled`.
fn close_cancels(w: &gtk4::Window, cancel: &gtk4::Button, answer: Rc<dyn Fn(Answer)>) {
    let shown = w.clone();
    cancel.connect_clicked(move |_| shown.close());
    w.connect_close_request(move |_| {
        answer(Answer::Canceled);
        glib::Propagation::Proceed
    });
}

#[derive(Clone, Copy)]
enum Pick {
    One,
    Many,
    Folder,
    Save,
}

fn choose(owner: &gtk4::Window, kind: FileKind, pick: Pick, answer: Rc<dyn Fn(Answer)>) {
    let save = matches!(pick, Pick::Save);
    let dialog = gtk4::FileDialog::builder()
        .title(catalog::chooser_title(kind, save))
        .modal(true)
        .build();
    if save && let Some(name) = catalog::chooser_name(kind) {
        dialog.set_initial_name(Some(name));
    }
    let path = |r: Result<gio::File, glib::Error>| r.ok().and_then(|f| f.path());
    match pick {
        Pick::One => dialog.open(Some(owner), gio::Cancellable::NONE, move |r| {
            answer(path(r).map_or(Answer::Canceled, Answer::Path))
        }),
        Pick::Folder => dialog.select_folder(Some(owner), gio::Cancellable::NONE, move |r| {
            answer(path(r).map_or(Answer::Canceled, Answer::Path))
        }),
        Pick::Save => dialog.save(Some(owner), gio::Cancellable::NONE, move |r| {
            answer(path(r).map_or(Answer::Canceled, Answer::Path))
        }),
        Pick::Many => dialog.open_multiple(Some(owner), gio::Cancellable::NONE, move |r| {
            let paths: Vec<PathBuf> = r
                .ok()
                .map(|list| {
                    (0..list.n_items())
                        .filter_map(|i| list.item(i).and_downcast::<gio::File>())
                        .filter_map(|f| f.path())
                        .collect()
                })
                .unwrap_or_default();
            answer(if paths.is_empty() {
                Answer::Canceled
            } else {
                Answer::Paths(paths)
            })
        }),
    }
}

/// The Show Key dialog: the key text, selectable, with Copy and Close. The
/// label is cleared when the dialog closes.
pub fn show_key(owner: &gtk4::Window, key: Secret) {
    let w = window(owner, catalog::SHOW_KEY_TITLE);
    let body = content();
    let note = gtk4::Label::new(Some(catalog::SHOW_KEY_TEXT));
    note.set_wrap(true);
    note.set_max_width_chars(60);
    note.set_halign(gtk4::Align::Start);
    body.append(&note);
    let text = gtk4::Label::new(Some(&key));
    text.set_selectable(true);
    text.set_wrap(true);
    text.set_wrap_mode(gtk4::pango::WrapMode::Char);
    text.set_max_width_chars(60);
    text.add_css_class("monospace");
    body.append(&text);
    let copy = button(catalog::COPY_KEY);
    let close = button(catalog::CLOSE);
    body.append(&buttons(&w, &[&copy, &close]));
    w.set_child(Some(&body));
    let shown = text.clone();
    copy.connect_clicked(move |b| b.clipboard().set_text(&shown.text()));
    let shown = w.clone();
    close.connect_clicked(move |_| shown.close());
    w.connect_close_request(move |_| {
        text.set_text("");
        glib::Propagation::Proceed
    });
    drop(key);
    w.present();
    close.grab_focus();
}

/// A modal window over `owner` showing `body` text in a scrolled, selectable
/// view with Copy and Close: Licenses, release notes.
pub fn text_window(owner: &impl IsA<gtk4::Window>, title: &str, body_text: &str) {
    let w = window(owner, title);
    w.set_resizable(true);
    w.set_default_size(640, 480);
    let body = content();
    let view = gtk4::TextView::new();
    view.set_editable(false);
    view.set_monospace(true);
    view.set_wrap_mode(gtk4::WrapMode::WordChar);
    view.buffer().set_text(body_text);
    let scroll = gtk4::ScrolledWindow::new();
    scroll.set_child(Some(&view));
    scroll.set_vexpand(true);
    body.append(&scroll);
    let copy = button(catalog::DIALOG_COPY);
    let close = button(catalog::CLOSE);
    body.append(&buttons(&w, &[&copy, &close]));
    w.set_child(Some(&body));
    let text = body_text.to_string();
    copy.connect_clicked(move |b| b.clipboard().set_text(&text));
    let shown = w.clone();
    close.connect_clicked(move |_| shown.close());
    w.present();
    close.grab_focus();
}
