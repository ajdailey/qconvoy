//! Help > Show Log and Help > Keyboard Shortcuts.

use std::cell::RefCell;
use std::rc::Rc;

use qconvoy_app::catalog;
use qconvoy_app::keymap::{self, KeyForm, Program, display};
use qconvoy_app::logs;

use crate::dialogs::crlf;
use crate::form::{self, Dialog};
use crate::frame::{Frame, FrameController};
use crate::layout::Width;
use crate::sys::controls::{self, Column, Kind};
use crate::sys::{Event, Handler, Hwnd, Notify, shell};

/// Show Log: the in-memory ring of INFO-and-above lines, refreshed as
/// lines arrive, with Copy and Close.
pub struct LogWindow {
    d: Dialog,
    body: Hwnd,
    copy: Hwnd,
    close: Hwnd,
}

fn log_text() -> String {
    crlf(
        &logs::get()
            .map(logs::Logs::lines)
            .unwrap_or_default()
            .join("\n"),
    )
}

/// Opens Show Log, or brings the open one forward.
pub fn show_log<C: FrameController>(frame: &Rc<Frame<C>>) {
    if let Some(w) = frame
        .log_window
        .borrow()
        .as_ref()
        .and_then(std::rc::Weak::upgrade)
        && !w.d.closed()
    {
        w.d.hwnd.activate();
        return;
    }
    let d = Dialog::new(frame.window, catalog::LOG_TITLE, true, frame.look());
    let body = d.add(Kind::Memo, 100, &log_text());
    let copy = d.add(Kind::Button, 101, catalog::DIALOG_COPY);
    let close = d.add(Kind::DefaultButton, form::OK, catalog::CLOSE);
    let l = Rc::new(LogWindow {
        d,
        body,
        copy,
        close,
    });
    l.d.route(l.clone());
    let w = l.d.width(140);
    let h = l.d.m.text.saturating_mul(28);
    l.layout(w, h);
    l.d.show(w, h, close);
    *frame.log_window.borrow_mut() = Some(Rc::downgrade(&l));
    frame.opened(l.d.hwnd);
}

impl LogWindow {
    /// Shows the ring's lines now.
    pub fn refresh(&self) {
        if !self.d.closed() {
            self.body.set_text(&log_text());
        }
    }

    fn layout(&self, w: i32, h: i32) {
        let m = self.d.m;
        let body = h
            .saturating_sub(m.line)
            .saturating_sub(m.pad.saturating_mul(2))
            .saturating_sub(m.gap);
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

impl Handler for LogWindow {
    fn event(&self, hwnd: Hwnd, event: Event<'_>) -> Option<isize> {
        match event {
            Event::Size => {
                let (w, h) = hwnd.client_size();
                self.layout(w, h);
                Some(0)
            }
            Event::Command { control, code, .. } if control == self.copy => {
                if code == controls::CLICKED {
                    let _ = shell::copy_text(hwnd, &self.body.text());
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

/// Every command of `program` as Command, Menu and Keys, in menu order.
pub fn shortcut_rows(program: Program) -> Vec<[String; 3]> {
    keymap::commands(program)
        .iter()
        .map(|c| {
            [
                display(c.label()),
                catalog::menu_path(c.menu),
                c.keys_for(KeyForm::Windows)
                    .map(|k| k.text(KeyForm::Windows))
                    .unwrap_or_default(),
            ]
        })
        .collect()
}

/// Help > Keyboard Shortcuts: a filter field over the commands, with Copy.
pub struct Shortcuts {
    d: Dialog,
    label: Hwnd,
    filter: Hwnd,
    table: Hwnd,
    copy: Hwnd,
    close: Hwnd,
    all: Vec<[String; 3]>,
    shown: RefCell<Vec<[String; 3]>>,
}

/// Opens Keyboard Shortcuts for `program`.
pub fn shortcuts<C: FrameController>(frame: &Rc<Frame<C>>, program: Program) {
    let d = Dialog::new(frame.window, catalog::SHORTCUTS_TITLE, true, frame.look());
    let label = d.add(Kind::Label, 99, catalog::FILTER);
    let filter = d.add(Kind::Edit, 100, "");
    controls::set_cue(filter, catalog::FILTER);
    let table = d.add(Kind::Table, 101, catalog::SHORTCUTS_TITLE);
    let copy = d.add(Kind::Button, 102, catalog::DIALOG_COPY);
    let close = d.add(Kind::DefaultButton, form::OK, catalog::CLOSE);
    let all = shortcut_rows(program);
    let keys_w = all
        .iter()
        .map(|r| d.m.label(d.hwnd, &d.font, &r[2]))
        .max()
        .unwrap_or(0)
        .saturating_add(d.m.gap.saturating_mul(2));
    controls::set_columns(
        table,
        &[
            Column {
                title: catalog::COLUMN_COMMAND,
                width: d.m.text.saturating_mul(14),
            },
            Column {
                title: catalog::COLUMN_MENU,
                width: d.m.text.saturating_mul(8),
            },
            Column {
                title: catalog::COLUMN_KEYS,
                width: keys_w,
            },
        ],
    );
    let s = Rc::new(Shortcuts {
        d,
        label,
        filter,
        table,
        copy,
        close,
        shown: RefCell::new(all.clone()),
        all,
    });
    s.d.route(s.clone());
    controls::set_count(table, s.shown.borrow().len());
    let w = s.d.width(80);
    let h = s.d.m.text.saturating_mul(36);
    s.layout(w, h);
    s.d.show(w, h, filter);
    frame.opened(s.d.hwnd);
}

impl Shortcuts {
    fn layout(&self, w: i32, h: i32) {
        let m = self.d.m;
        let table = h
            .saturating_sub(m.line.saturating_mul(2))
            .saturating_sub(m.pad.saturating_mul(2))
            .saturating_sub(m.gap.saturating_mul(2));
        self.d.lay(
            w,
            &[
                (
                    vec![
                        (
                            self.label,
                            Width::Fixed(m.label(self.d.hwnd, &self.d.font, catalog::FILTER)),
                        ),
                        (self.filter, Width::Fill),
                    ],
                    m.line,
                ),
                (vec![(self.table, Width::Fill)], table),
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

    fn refilter(&self) {
        let q = self.filter.text().to_lowercase();
        let shown: Vec<[String; 3]> = self
            .all
            .iter()
            .filter(|r| q.is_empty() || r.iter().any(|c| c.to_lowercase().contains(&q)))
            .cloned()
            .collect();
        let n = shown.len();
        *self.shown.borrow_mut() = shown;
        controls::set_count(self.table, n);
    }
}

impl Handler for Shortcuts {
    fn event(&self, hwnd: Hwnd, event: Event<'_>) -> Option<isize> {
        match event {
            Event::Size => {
                let (w, h) = hwnd.client_size();
                self.layout(w, h);
                Some(0)
            }
            Event::Command { control, code, .. } if control == self.filter => {
                if code == controls::EDIT_CHANGED {
                    self.refilter();
                }
                Some(0)
            }
            Event::Notify {
                what:
                    Notify::ListText {
                        item,
                        column,
                        mut slot,
                    },
                ..
            } => {
                if let Some(text) = self.shown.borrow().get(item).and_then(|r| r.get(column)) {
                    slot.set(text);
                }
                Some(0)
            }
            Event::Command { control, code, .. } if control == self.copy => {
                if code == controls::CLICKED {
                    let text: Vec<String> =
                        self.shown.borrow().iter().map(|r| r.join("\t")).collect();
                    let _ = shell::copy_text(hwnd, &text.join("\r\n"));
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
