//! The About dialog and the update dialog, laid out from `qconvoy-app`'s
//! models.

use std::rc::Rc;

use gtk4::prelude::*;
use qconvoy_app::about::{self, About, PROJECT_URL};
use qconvoy_app::catalog;
use qconvoy_app::prefs::Channel;
use qconvoy_app::view::{Answer, UpdateAsk};

use crate::dialogs::{button, buttons, content, text_window, window};

fn label(text: &str) -> gtk4::Label {
    let l = gtk4::Label::new(Some(text));
    l.set_halign(gtk4::Align::Start);
    l.set_xalign(0.0);
    l
}

/// Opens About over `owner`: the icon in the theme's variant, the title,
/// the fixed lines with the project link, the runtime facts, Licenses, Copy
/// Details and Close. `open_url` opens the project page.
pub fn about(
    owner: &gtk4::Window,
    model: &About,
    icon: &str,
    dark: bool,
    open_url: Rc<dyn Fn(String)>,
) {
    let w = window(owner, &model.title());
    let body = content();
    let top = gtk4::Box::new(gtk4::Orientation::Horizontal, crate::widgets::GROUP);
    let image = crate::icons::app_image(icon, dark);
    image.set_valign(gtk4::Align::Start);
    top.append(&image);
    let column = gtk4::Box::new(gtk4::Orientation::Vertical, crate::widgets::UNIT);
    let title = label(&model.title());
    title.add_css_class("title-3");
    title.set_attributes(Some(&{
        let a = gtk4::pango::AttrList::new();
        a.insert(gtk4::pango::AttrInt::new_weight(gtk4::pango::Weight::Bold));
        a
    }));
    column.append(&title);
    for line in model.lines() {
        if line == PROJECT_URL {
            let link = gtk4::LinkButton::with_label(PROJECT_URL, PROJECT_URL);
            link.set_halign(gtk4::Align::Start);
            let open = Rc::clone(&open_url);
            link.connect_activate_link(move |_| {
                open(PROJECT_URL.to_string());
                gtk4::glib::Propagation::Stop
            });
            column.append(&link);
        } else {
            column.append(&label(line));
        }
    }
    let facts = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    facts.set_margin_top(crate::widgets::UNIT);
    for fact in model.facts() {
        let l = label(&fact);
        l.add_css_class("caption");
        l.set_selectable(true);
        facts.append(&l);
    }
    column.append(&facts);
    top.append(&column);
    body.append(&top);
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, crate::widgets::UNIT);
    row.set_margin_top(crate::widgets::GROUP - crate::widgets::UNIT);
    let licenses = button(catalog::LICENSES);
    let copy = button(catalog::COPY_DETAILS);
    let close = button(catalog::CLOSE);
    row.append(&licenses);
    row.append(&copy);
    let spacer = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    row.append(&spacer);
    row.append(&close);
    w.set_default_widget(Some(&close));
    body.append(&row);
    w.set_child(Some(&body));
    let owner_about = w.clone();
    licenses.connect_clicked(move |_| {
        text_window(
            &owner_about,
            &qconvoy_app::keymap::display(catalog::LICENSES),
            &about::licenses(),
        );
    });
    let details = model.details();
    copy.connect_clicked(move |b| b.clipboard().set_text(&details));
    let shown = w.clone();
    close.connect_clicked(move |_| shown.close());
    // Enter closes too.
    let keys = gtk4::ShortcutController::new();
    keys.add_shortcut(gtk4::Shortcut::new(
        gtk4::ShortcutTrigger::parse_string("Return"),
        Some(gtk4::NamedAction::new("window.close")),
    ));
    w.add_controller(keys);
    w.present();
    close.grab_focus();
}

/// Opens the update dialog: the message, the notes of a newer release, the
/// two update options and Open Release Page where offered. `options`
/// receives each change of the options; `answer` the button, once (see
/// `dialogs::once`). Returns the dialog window.
pub fn update(
    owner: &gtk4::Window,
    ask: &UpdateAsk,
    options: Rc<dyn Fn(bool, Channel)>,
    answer: Rc<dyn Fn(Answer)>,
) -> gtk4::Window {
    let w = window(owner, catalog::UPDATE_TITLE);
    let body = content();
    let message = label(&ask.message());
    message.set_wrap(true);
    message.set_max_width_chars(60);
    body.append(&message);
    if !ask.notes().is_empty() {
        let notes = gtk4::TextView::new();
        notes.set_editable(false);
        notes.set_wrap_mode(gtk4::WrapMode::WordChar);
        notes.buffer().set_text(ask.notes());
        let scroll = gtk4::ScrolledWindow::new();
        scroll.set_child(Some(&notes));
        scroll.set_min_content_height(160);
        scroll.set_min_content_width(480);
        body.append(&scroll);
    }
    let startup =
        gtk4::CheckButton::with_mnemonic(&crate::menus::mnemonic_label(catalog::CHECK_AT_STARTUP));
    startup.set_active(ask.at_startup);
    body.append(&startup);
    let channels = [Channel::Stable, Channel::Testing];
    let names: Vec<&str> = channels.iter().map(|c| catalog::channel(*c)).collect();
    let channel = gtk4::DropDown::from_strings(&names);
    channel.set_selected(u32::from(ask.channel == Channel::Testing));
    let channel_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let channel_label =
        gtk4::Label::with_mnemonic(&crate::menus::mnemonic_label(catalog::UPDATE_CHANNEL));
    channel_label.set_mnemonic_widget(Some(&channel));
    channel_row.append(&channel_label);
    channel_row.append(&channel);
    body.append(&channel_row);
    let send = {
        let startup = startup.clone();
        let channel = channel.clone();
        move || {
            let c = if channel.selected() == 1 {
                Channel::Testing
            } else {
                Channel::Stable
            };
            options(startup.is_active(), c);
        }
    };
    let send = Rc::new(send);
    let close = button(catalog::CLOSE);
    let mut list = Vec::new();
    let release = ask
        .offers_release_page()
        .then(|| button(catalog::OPEN_RELEASE_PAGE));
    if let Some(r) = &release {
        list.push(r);
    }
    list.push(&close);
    body.append(&buttons(&w, &list));
    w.set_child(Some(&body));
    crate::widgets::fit_widest(&channel, &names);
    let on = Rc::clone(&send);
    startup.connect_toggled(move |_| on());
    let on = Rc::clone(&send);
    channel.connect_selected_notify(move |_| on());
    if let Some(r) = &release {
        let on = Rc::clone(&answer);
        let shown = w.clone();
        r.connect_clicked(move |_| {
            on(Answer::Yes);
            shown.close();
        });
    }
    let shown = w.clone();
    close.connect_clicked(move |_| shown.close());
    w.connect_close_request(move |_| {
        answer(Answer::Canceled);
        gtk4::glib::Propagation::Proceed
    });
    w.present();
    close.grab_focus();
    w
}
