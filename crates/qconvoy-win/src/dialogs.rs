//! The `Ask` dialogs (a text, a confirmation, key text, the file
//! choosers), Show Key and the text windows. Each is a [`Dialog`]; its
//! answer reaches the controller once, Cancel when closed any other way.

use std::cell::RefCell;
use std::rc::Rc;

use qconvoy_app::catalog;
use qconvoy_app::keymap::display;
use qconvoy_app::labels::{self, Control, Part};
use qconvoy_app::parts;
use qconvoy_app::view::{Answer, Ask, AskId, FileKind, Secret};

use crate::form::{self, Dialog};
use crate::frame::{Frame, FrameController};
use crate::layout::Width;
use crate::sys::controls::{self, Kind};
use crate::sys::shell::{self, Pick};
use crate::sys::{Event, Handler, Hwnd};
use crate::textfill::{self, TextFill};

/// A dialog's answer callback, run once.
pub type Respond = Box<dyn FnOnce(Answer)>;

/// Opens the dialog of `ask` over the frame's owner; `Update` opens the
/// update dialog.
pub fn ask<C: FrameController>(frame: &Rc<Frame<C>>, id: AskId, ask: Ask) {
    let weak = Rc::downgrade(frame);
    let respond: Respond = Box::new(move |answer| {
        if let Some(f) = weak.upgrade() {
            f.answer(id, answer);
        }
    });
    let owner = frame.owner();
    let look = frame.look();
    match ask {
        Ask::Text {
            title,
            prompt,
            initial,
        } => frame.opened(Prompt::open(
            owner, look, title, prompt, &initial, false, respond,
        )),
        Ask::KeyText => frame.opened(Prompt::open(
            owner,
            look,
            catalog::ENTER_KEY_TITLE,
            catalog::ENTER_KEY_PROMPT,
            "",
            true,
            respond,
        )),
        Ask::Confirm { title, text } => {
            frame.opened(Confirm::open(owner, look, title, &text, respond))
        }
        Ask::OpenFiles(kind) => choose(owner, kind, Pick::OpenMany, respond),
        Ask::Open(kind) => {
            let pick = match kind {
                FileKind::SendFolder | FileKind::Directory => Pick::Folder,
                _ => Pick::Open,
            };
            choose(owner, kind, pick, respond);
        }
        Ask::Save(kind) => choose(owner, kind, Pick::Save, respond),
        Ask::Update(update) => crate::about::update(frame, &update, respond),
    }
}

fn choose(owner: Hwnd, kind: FileKind, pick: Pick, respond: Respond) {
    let title = catalog::chooser_title(kind, pick == Pick::Save);
    let name = (pick == Pick::Save)
        .then(|| catalog::chooser_name(kind))
        .flatten();
    let types = catalog::chooser_types(kind);
    let mut paths = shell::choose(owner, title, pick, name, types);
    let answer = match (pick, paths.len()) {
        (_, 0) => Answer::Canceled,
        (Pick::OpenMany, _) => Answer::Paths(paths),
        _ => paths.pop().map_or(Answer::Canceled, Answer::Path),
    };
    respond(answer);
}

/// A one-line text or masked key text, with OK and Cancel.
struct Prompt {
    d: Dialog,
    label: Hwnd,
    prompt: String,
    field: Hwnd,
    cancel: Hwnd,
    ok: Hwnd,
    secret: bool,
    respond: RefCell<Option<Respond>>,
}

impl Prompt {
    fn open(
        owner: Hwnd,
        look: form::Look,
        title: &str,
        prompt: &str,
        initial: &str,
        secret: bool,
        respond: Respond,
    ) -> Hwnd {
        let d = Dialog::new(owner, title, false, look);
        let label = d.add(Kind::Paragraph, 100, prompt);
        parts::mark("label");
        let kind = if secret { Kind::Password } else { Kind::Edit };
        let field = d.add(kind, 101, initial);
        parts::mark("field");
        if secret {
            let l = labels::label(Control::Part(Part::KeyText));
            d.tips.set(field, l.hint);
            parts::mark("tip");
        }
        let ok = d.add(Kind::DefaultButton, form::OK, catalog::OK);
        let cancel = d.add(Kind::Button, form::CANCEL, catalog::CANCEL);
        parts::mark("buttons");
        let p = Rc::new(Prompt {
            d,
            label,
            prompt: prompt.to_string(),
            field,
            cancel,
            ok,
            secret,
            respond: RefCell::new(Some(respond)),
        });
        p.d.route(p.clone());
        let w = p.d.width(56);
        let h = p.layout(w);
        controls::edit(field, controls::EditOp::SelectAll);
        p.d.show(w, h, field);
        p.d.hwnd
    }

    fn layout(&self, w: i32) -> i32 {
        let m = self.d.m;
        self.d.lay(
            w,
            &[
                (
                    vec![(self.label, Width::Fill)],
                    self.d.wrapped(w, &self.prompt),
                ),
                (vec![(self.field, Width::Fill)], m.line),
                (
                    self.d
                        .buttons(&[(self.ok, catalog::OK), (self.cancel, catalog::CANCEL)]),
                    m.line,
                ),
            ],
        )
    }

    fn finish(&self, answer: Answer) {
        if let Some(r) = self.respond.borrow_mut().take() {
            r(answer);
        }
        self.d.close();
    }
}

impl Handler for Prompt {
    fn event(&self, _: Hwnd, event: Event<'_>) -> Option<isize> {
        match event {
            Event::Command { id: form::OK, .. } => {
                let answer = if self.secret {
                    let text = controls::secret_text(self.field);
                    self.field.set_text("");
                    Answer::Secret(Secret(text))
                } else {
                    Answer::Text(self.field.text())
                };
                self.finish(answer);
                Some(0)
            }
            Event::Command {
                id: form::CANCEL, ..
            }
            | Event::Close => {
                self.finish(Answer::Canceled);
                Some(0)
            }
            Event::Destroy => {
                if let Some(r) = self.respond.borrow_mut().take() {
                    r(Answer::Canceled);
                }
                self.d.common(&event)
            }
            other => self.d.common(&other),
        }
    }
}

/// A question with Yes and No.
struct Confirm {
    d: Dialog,
    respond: RefCell<Option<Respond>>,
}

impl Confirm {
    fn open(owner: Hwnd, look: form::Look, title: &str, text: &str, respond: Respond) -> Hwnd {
        let d = Dialog::new(owner, title, false, look);
        let label = d.add(Kind::Paragraph, 100, text);
        let yes = d.add(Kind::DefaultButton, form::OK, catalog::YES);
        let no = d.add(Kind::Button, form::CANCEL, catalog::NO);
        parts::mark("controls");
        let c = Rc::new(Confirm {
            d,
            respond: RefCell::new(Some(respond)),
        });
        c.d.route(c.clone());
        let w = c.d.width(64);
        let m = c.d.m;
        let h = c.d.lay(
            w,
            &[
                (vec![(label, Width::Fill)], c.d.wrapped(w, text)),
                (
                    c.d.buttons(&[(yes, catalog::YES), (no, catalog::NO)]),
                    m.line,
                ),
            ],
        );
        c.d.show(w, h, yes);
        c.d.hwnd
    }

    fn finish(&self, answer: Answer) {
        if let Some(r) = self.respond.borrow_mut().take() {
            r(answer);
        }
        self.d.close();
    }
}

impl Handler for Confirm {
    fn event(&self, _: Hwnd, event: Event<'_>) -> Option<isize> {
        match event {
            Event::Command { id: form::OK, .. } => {
                self.finish(Answer::Yes);
                Some(0)
            }
            Event::Command {
                id: form::CANCEL, ..
            }
            | Event::Close => {
                self.finish(Answer::Canceled);
                Some(0)
            }
            Event::Destroy => {
                if let Some(r) = self.respond.borrow_mut().take() {
                    r(Answer::Canceled);
                }
                self.d.common(&event)
            }
            other => self.d.common(&other),
        }
    }
}

/// Show Key: the key text, Copy Key and Close. The text is cleared from the
/// field when the window closes.
struct ShowKey {
    d: Dialog,
    text: Hwnd,
    copy: Hwnd,
}

/// Opens Show Key with `key`.
pub fn show_key<C: FrameController>(frame: &Rc<Frame<C>>, key: Secret) {
    let d = Dialog::new(frame.owner(), catalog::SHOW_KEY_TITLE, false, frame.look());
    let note = d.add(Kind::Paragraph, 100, catalog::SHOW_KEY_TEXT);
    let text = d.add(Kind::ReadOnly, 101, &key);
    drop(key);
    let copy = d.add(Kind::Button, 102, catalog::COPY_KEY);
    let close = d.add(Kind::DefaultButton, form::OK, catalog::CLOSE);
    let s = Rc::new(ShowKey { d, text, copy });
    s.d.route(s.clone());
    let w = s.d.width(72);
    let m = s.d.m;
    let h = s.d.lay(
        w,
        &[
            (
                vec![(note, Width::Fill)],
                s.d.wrapped(w, catalog::SHOW_KEY_TEXT),
            ),
            (vec![(text, Width::Fill)], m.line),
            (
                s.d.buttons(&[(copy, catalog::COPY_KEY), (close, catalog::CLOSE)]),
                m.line,
            ),
        ],
    );
    s.d.show(w, h, close);
    frame.opened(s.d.hwnd);
}

impl Handler for ShowKey {
    fn event(&self, _: Hwnd, event: Event<'_>) -> Option<isize> {
        match event {
            Event::Command { control, code, .. } if control == self.copy => {
                if code == controls::CLICKED {
                    let key = controls::secret_text(self.text);
                    let _ = shell::copy_text(self.d.hwnd, &key);
                }
                Some(0)
            }
            Event::Command {
                id: form::OK | form::CANCEL,
                ..
            }
            | Event::Close => {
                self.text.set_text("");
                self.d.close();
                Some(0)
            }
            other => self.d.common(&other),
        }
    }
}

/// A read-only text window with Copy and Close.
pub struct TextWindow {
    d: Dialog,
    body: Hwnd,
    copy: Hwnd,
    close: Hwnd,
    fill: RefCell<Option<TextFill>>,
}

/// The [`TextWindow`] timer that puts in the next chunk of its text.
const FILL_TIMER: usize = 1;

/// Opens a text window titled `title` over the frame's main window.
pub fn text_window<C: FrameController>(frame: &Rc<Frame<C>>, title: &str, text: &str) {
    let hwnd = open_text(frame.window, frame.look(), title, text);
    frame.opened(hwnd);
}

/// Opens a text window over `owner`; returns its window.
pub fn open_text(owner: Hwnd, look: form::Look, title: &str, text: &str) -> Hwnd {
    let d = Dialog::new(owner, title, true, look);
    let body = d.add(Kind::Note, 100, "");
    let copy = d.add(Kind::Button, 101, catalog::DIALOG_COPY);
    let close = d.add(Kind::DefaultButton, form::OK, catalog::CLOSE);
    let t = Rc::new(TextWindow {
        d,
        body,
        copy,
        close,
        fill: RefCell::new(None),
    });
    t.d.route(t.clone());
    let w = t.d.width(110);
    let h = t.d.height(t.d.m.text.saturating_mul(30));
    t.layout(w, h);
    t.d.show(w, h, close);
    let fill = TextFill::start(t.body, crlf(text));
    if !fill.done() {
        t.d.hwnd.set_timer(FILL_TIMER, textfill::TICK_MS);
    }
    *t.fill.borrow_mut() = Some(fill);
    t.d.hwnd
}

impl TextWindow {
    fn layout(&self, w: i32, h: i32) {
        let m = self.d.m;
        let body = self.d.body(h, 1);
        self.d.lay(
            w,
            &[
                (vec![(self.body, Width::Fill)], body),
                (
                    self.d.buttons(&[
                        (self.copy, catalog::DIALOG_COPY),
                        (self.close, catalog::CLOSE),
                    ]),
                    m.line,
                ),
            ],
        );
    }
}

impl Handler for TextWindow {
    fn event(&self, hwnd: Hwnd, event: Event<'_>) -> Option<isize> {
        match event {
            Event::Size => {
                let (w, h) = hwnd.client_size();
                self.layout(w, h);
                Some(0)
            }
            Event::Timer(FILL_TIMER) => {
                let more = self.fill.borrow().as_ref().is_some_and(TextFill::next);
                if !more {
                    hwnd.kill_timer(FILL_TIMER);
                }
                Some(0)
            }
            Event::Command { control, code, .. } if control == self.copy => {
                if code == controls::CLICKED
                    && let Some(f) = self.fill.borrow().as_ref()
                {
                    let _ = shell::copy_text(self.d.hwnd, f.text());
                }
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

/// `text` with every line ending as CRLF, which an edit control shows as a
/// line break.
pub fn crlf(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}

/// The label of a dialog button without its mnemonic, for measuring.
pub fn plain(label: &str) -> String {
    display(label)
}
