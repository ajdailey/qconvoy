//! The About dialog and the update dialog, laid out from `qconvoy-app`'s
//! models.

use std::rc::Rc;

use objc2_app_kit::{NSButtonType, NSControlStateValueOff, NSControlStateValueOn, NSWindow};
use objc2_foundation::NSString;
use qconvoy_app::about::{self, About, PROJECT_URL};
use qconvoy_app::catalog;
use qconvoy_app::prefs::Channel;
use qconvoy_app::view::{Answer, UpdateAsk};

use crate::dialogs::{self, Row, Sheet, message, view};
use crate::frame::{Frame, FrameController};
use crate::icons::Icon;
use crate::widgets::{self, Weight};

/// Opens About over the main window: the program icon for the appearance,
/// the title, the fixed lines with the project link, the runtime facts
/// (selectable), Licenses, Copy Details and Close.
pub fn about<C: FrameController>(frame: &Rc<Frame<C>>, model: &About) {
    let s = Sheet::new(&frame.window, &model.title(), 420.0, false);
    s.add(Row::View {
        view: view(&frame.app_image()),
        height: Some(48.0),
        fill: false,
    });
    for line in model.lines() {
        if line == PROJECT_URL {
            let weak = Rc::downgrade(frame);
            let link = s.button(PROJECT_URL, None, move || {
                if let Some(f) = weak.upgrade() {
                    f.open_url(PROJECT_URL);
                }
            });
            link.setBordered(false);
            link.setContentTintColor(Some(&objc2_app_kit::NSColor::linkColor()));
            s.add(Row::Line(vec![view(&link)]));
        } else {
            s.add(Row::View {
                view: view(&message(line, 420.0)),
                height: None,
                fill: false,
            });
        }
    }
    for fact in model.facts() {
        let l = widgets::label(&fact);
        l.setSelectable(true);
        l.setFont(Some(&widgets::font(Weight::Small)));
        s.add(Row::View {
            view: view(&l),
            height: None,
            fill: false,
        });
    }
    let window = frame.window.clone();
    let licenses = s.button(catalog::LICENSES, None, move || {
        if let Some(sheet) = window.attachedSheet() {
            dialogs::text_window(
                &sheet,
                &qconvoy_app::keymap::display(catalog::LICENSES),
                &about::licenses(),
            );
        }
    });
    let details = model.details();
    let copy = s.button(catalog::COPY_DETAILS, Some(Icon::Copy), move || {
        crate::sys::copy_text(&details);
    });
    let close = s.close_button();
    s.add(Row::Buttons {
        left: vec![licenses, copy],
        right: vec![close.clone()],
    });
    s.present(Some(&close));
}

/// Opens the update dialog: the message, the notes of a newer release, the
/// two update options and Open Release Page where offered. `options`
/// receives each change of the options; `answer` the button, once.
pub fn update(
    owner: &NSWindow,
    ask: &UpdateAsk,
    options: Rc<dyn Fn(bool, Channel)>,
    answer: Rc<dyn Fn(Answer)>,
) {
    let s = Sheet::new(owner, catalog::UPDATE_TITLE, 460.0, false);
    s.add(Row::View {
        view: view(&message(&ask.message(), 460.0)),
        height: None,
        fill: false,
    });
    if !ask.notes().is_empty() {
        let (scroll, _) = dialogs::text_area(ask.notes());
        s.add(Row::View {
            view: view(&scroll),
            height: Some(160.0),
            fill: false,
        });
    }
    let startup = widgets::check(catalog::CHECK_AT_STARTUP);
    startup.setButtonType(NSButtonType::Switch);
    startup.setState(if ask.at_startup {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
    let channel = widgets::popup();
    for c in [Channel::Stable, Channel::Testing] {
        channel.addItemWithTitle(&NSString::from_str(catalog::channel(c)));
    }
    channel.selectItemAtIndex(isize::from(ask.channel == Channel::Testing));
    let send = {
        let startup = startup.clone();
        let channel = channel.clone();
        Rc::new(move || {
            let c = if channel.indexOfSelectedItem() == 1 {
                Channel::Testing
            } else {
                Channel::Stable
            };
            options(startup.state() == NSControlStateValueOn, c);
        })
    };
    let on = Rc::clone(&send);
    s.on_action(&startup, move || on());
    s.on_action(&channel, move || send());
    s.add(Row::View {
        view: view(&startup),
        height: None,
        fill: false,
    });
    let label = widgets::label(&qconvoy_app::keymap::display(catalog::UPDATE_CHANNEL));
    s.add(Row::Line(vec![view(&label), view(&channel)]));
    let mut right = Vec::new();
    if ask.offers_release_page() {
        let yes = Rc::clone(&answer);
        let sheet = Rc::downgrade(&s);
        right.push(s.button(catalog::OPEN_RELEASE_PAGE, None, move || {
            yes(Answer::Yes);
            if let Some(s) = sheet.upgrade() {
                s.close();
            }
        }));
    }
    let close = s.close_button();
    right.push(close.clone());
    s.on_end(move || answer(Answer::Canceled));
    s.add(Row::Buttons {
        left: Vec::new(),
        right,
    });
    s.present(Some(&close));
}
