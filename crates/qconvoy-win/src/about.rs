//! About and the update dialog.
//!
//! About shows the program icon at 48 logical px in the variant of the
//! theme, the bold title, the fixed lines with the project link, the
//! runtime facts (selectable), and Licenses, Copy Details and Close. The
//! link opens the fixed project URL only.

use std::cell::RefCell;
use std::rc::Rc;

use qconvoy_app::about::{self, About, PROJECT_URL};
use qconvoy_app::catalog;
use qconvoy_app::keymap::display;
use qconvoy_app::parts;
use qconvoy_app::prefs::Channel;
use qconvoy_app::view::{Answer, UpdateAsk};

use crate::dialogs::{Respond, crlf, open_text};
use crate::form::{self, Dialog, Look};
use crate::frame::{Frame, FrameController};
use crate::icons;
use crate::layout::Width;
use crate::sys::controls::{self, Kind};
use crate::sys::edits;
use crate::sys::gdi::{self, Font, Icon as HIcon};
use crate::sys::{Event, Handler, Hwnd, Notify, shell};

struct AboutWindow {
    d: Dialog,
    licenses: Hwnd,
    copy: Hwnd,
    link: Hwnd,
    details: String,
    look: Look,
    open_url: Box<dyn Fn(&str)>,
    _image: Option<HIcon>,
    _bold: Font,
}

/// Opens About for `model`.
pub fn about<C: FrameController>(frame: &Rc<Frame<C>>, model: &About) {
    let look = frame.look();
    let d = Dialog::new(frame.window, &model.title(), false, look.clone());
    let side = d.m.text.saturating_mul(4).max(48);
    let image = d.add(Kind::Image, 100, "");
    let icon = icons::app_icon(model.program, !look.current.dark(), side);
    if let Some(i) = &icon {
        controls::set_image(image, i);
    }
    parts::mark("app-icon");
    let title = d.add(Kind::Text, 101, &model.title());
    let bold = Font::message(d.hwnd.dpi(), look.zoom, true);
    controls::set_font(title, &bold);
    let mut lines = Vec::new();
    let mut link = Hwnd::NONE;
    for (i, line) in (102u16..).zip(model.lines()) {
        let c = if line == PROJECT_URL {
            link = d.add(Kind::Link, i, &format!("<a>{PROJECT_URL}</a>"));
            link
        } else {
            d.add(Kind::Text, i, line)
        };
        lines.push(c);
    }
    let facts_text = model.facts();
    let facts = d.add(Kind::Memo, 110, &crlf(&facts_text.join("\n")));
    let licenses = d.add(Kind::Button, 111, catalog::LICENSES);
    let copy = d.add(Kind::Button, 112, catalog::COPY_DETAILS);
    let close = d.add(Kind::DefaultButton, form::OK, catalog::CLOSE);
    parts::mark("controls");
    let weak = Rc::downgrade(frame);
    let a = Rc::new(AboutWindow {
        d,
        licenses,
        copy,
        link,
        details: model.details(),
        look,
        open_url: Box::new(move |url| {
            if let Some(f) = weak.upgrade() {
                f.open_url(url);
            }
        }),
        _image: icon,
        _bold: bold,
    });
    a.d.route(a.clone());
    let m = a.d.m;
    let w = a.d.width(90);
    let col = side.saturating_add(m.pad.saturating_mul(2));
    let inner = w.saturating_sub(col).saturating_sub(m.pad);
    image.place(crate::sys::Rect {
        x: m.pad,
        y: m.pad,
        w: side,
        h: side,
    });
    let mut y = m.pad;
    let mut put = |c: Hwnd, h: i32| {
        c.place(crate::sys::Rect {
            x: col,
            y,
            w: inner,
            h,
        });
        y = y.saturating_add(h).saturating_add(m.gap);
    };
    put(title, m.text.saturating_mul(3) / 2);
    for c in &lines {
        put(*c, m.text.saturating_add(4));
    }
    // Every line above the horizontal scroll bar, inside the edit's border.
    let count = i32::try_from(facts_text.len()).unwrap_or(1);
    let text_h = m.text.saturating_mul(count);
    let border = m.line.saturating_sub(m.text);
    put(
        facts,
        text_h
            .saturating_add(border)
            .saturating_add(gdi::scroll_height(a.d.hwnd.dpi())),
    );
    let y = y.saturating_add(m.gap);
    let row = [
        (
            licenses,
            Width::Fixed(m.button(a.d.hwnd, &a.d.font, catalog::LICENSES, false)),
        ),
        (
            copy,
            Width::Fixed(m.button(a.d.hwnd, &a.d.font, catalog::COPY_DETAILS, false)),
        ),
        (Hwnd::NONE, Width::Fill),
        (
            close,
            Width::Fixed(m.button(a.d.hwnd, &a.d.font, catalog::CLOSE, false)),
        ),
    ];
    crate::layout::row(
        &row,
        m.pad,
        y,
        w.saturating_sub(m.pad.saturating_mul(2)),
        m.line,
        m.gap,
    );
    let h = y.saturating_add(m.line).saturating_add(m.pad);
    a.d.show(w, h, close);
    frame.opened(a.d.hwnd);
}

impl Handler for AboutWindow {
    fn event(&self, _: Hwnd, event: Event<'_>) -> Option<isize> {
        match event {
            Event::Command { control, code, .. } if control == self.licenses => {
                if code == controls::CLICKED {
                    open_text(
                        self.d.hwnd,
                        self.look.clone(),
                        &display(catalog::LICENSES),
                        &about::licenses(),
                    );
                }
                Some(0)
            }
            Event::Command { control, code, .. } if control == self.copy => {
                if code == controls::CLICKED {
                    let _ = shell::copy_text(self.d.hwnd, &self.details);
                }
                Some(0)
            }
            Event::Notify {
                from,
                what: Notify::Link,
            } if from == self.link => {
                (self.open_url)(PROJECT_URL);
                Some(0)
            }
            Event::Command {
                id: form::OK | form::CANCEL,
                ..
            }
            | Event::Close => {
                self.d.close();
                Some(0)
            }
            other => self.d.common(&other),
        }
    }
}

struct Update {
    d: Dialog,
    startup: Hwnd,
    channel: Hwnd,
    release: Hwnd,
    options: Box<dyn Fn(bool, Channel)>,
    /// Clears the frame's `update_dialog` while it still names this dialog.
    forget: Box<dyn Fn(Hwnd)>,
    respond: RefCell<Option<Respond>>,
}

/// Opens the update dialog for `ask`.
pub fn update<C: FrameController>(frame: &Rc<Frame<C>>, ask: &UpdateAsk, respond: Respond) {
    let d = Dialog::new(frame.owner(), catalog::UPDATE_TITLE, false, frame.look());
    let message = d.add(Kind::Paragraph, 100, &ask.message());
    let notes = (!ask.notes().is_empty()).then(|| d.add(Kind::Note, 101, ""));
    let startup = d.add(Kind::Check, 102, catalog::CHECK_AT_STARTUP);
    controls::set_checked(startup, ask.at_startup);
    let channel_label = d.add(Kind::FieldLabel, 103, catalog::UPDATE_CHANNEL);
    let channel = d.add(Kind::Combo, 104, "");
    let names: Vec<String> = [Channel::Stable, Channel::Testing]
        .iter()
        .map(|c| catalog::channel(*c).to_string())
        .collect();
    controls::set_items(
        channel,
        &names,
        Some(usize::from(ask.channel == Channel::Testing)),
    );
    let release = if ask.offers_release_page() {
        d.add(Kind::Button, 105, catalog::OPEN_RELEASE_PAGE)
    } else {
        Hwnd::NONE
    };
    let close = d.add(Kind::DefaultButton, form::OK, catalog::CLOSE);
    let weak = Rc::downgrade(frame);
    let gone = Rc::downgrade(frame);
    let u = Rc::new(Update {
        d,
        startup,
        channel,
        release,
        options: Box::new(move |at_startup, channel| {
            if let Some(f) = weak.upgrade() {
                f.shell.with("update-options", |c| {
                    c.set_update_options(at_startup, channel)
                });
            }
        }),
        forget: Box::new(move |dialog| {
            if let Some(f) = gone.upgrade()
                && f.update_dialog.get() == dialog
            {
                f.update_dialog.set(Hwnd::NONE);
            }
        }),
        respond: RefCell::new(Some(respond)),
    });
    u.d.route(u.clone());
    let m = u.d.m;
    let w = u.d.width(80);
    let label_w = m.label(u.d.hwnd, &u.d.font, &display(catalog::UPDATE_CHANNEL));
    let mut rows = vec![(vec![(message, Width::Fill)], u.d.wrapped(w, &ask.message()))];
    if let Some(n) = notes {
        rows.push((vec![(n, Width::Fill)], m.text.saturating_mul(10)));
    }
    rows.push((vec![(startup, Width::Fill)], m.line));
    rows.push((
        vec![
            (channel_label, Width::Fixed(label_w)),
            (channel, Width::Fixed(m.combo(u.d.hwnd, &u.d.font, &names))),
        ],
        m.line,
    ));
    let mut buttons = Vec::new();
    if !release.is_none() {
        buttons.push((release, catalog::OPEN_RELEASE_PAGE));
    }
    buttons.push((close, catalog::CLOSE));
    rows.push((u.d.buttons(&buttons), m.line));
    let h = u.d.lay(w, &rows);
    u.d.show(w, h, close);
    if let Some(n) = notes {
        edits::set_long_text(n, &crlf(ask.notes()));
    }
    frame.opened(u.d.hwnd);
    frame.update_dialog.set(u.d.hwnd);
}

impl Update {
    fn finish(&self, answer: Answer) {
        if let Some(r) = self.respond.borrow_mut().take() {
            r(answer);
        }
        self.d.close();
    }

    fn send_options(&self) {
        let channel = if controls::selected_item(self.channel) == Some(1) {
            Channel::Testing
        } else {
            Channel::Stable
        };
        (self.options)(controls::checked(self.startup), channel);
    }
}

impl Handler for Update {
    fn event(&self, _: Hwnd, event: Event<'_>) -> Option<isize> {
        match event {
            Event::Command { control, code, .. } if control == self.startup => {
                if code == controls::CLICKED {
                    self.send_options();
                }
                Some(0)
            }
            Event::Command { control, code, .. } if control == self.channel => {
                if code == controls::COMBO_CHANGED {
                    self.send_options();
                }
                Some(0)
            }
            Event::Command { control, code, .. }
                if control == self.release && !control.is_none() =>
            {
                if code == controls::CLICKED {
                    self.finish(Answer::Yes);
                }
                Some(0)
            }
            Event::Command {
                id: form::OK | form::CANCEL,
                ..
            }
            | Event::Close => {
                self.finish(Answer::Canceled);
                Some(0)
            }
            Event::Destroy => {
                (self.forget)(self.d.hwnd);
                if let Some(r) = self.respond.borrow_mut().take() {
                    r(Answer::Canceled);
                }
                self.d.common(&event)
            }
            other => self.d.common(&other),
        }
    }
}
