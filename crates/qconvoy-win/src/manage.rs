//! File > Manage Profiles: the profile list with Rename, Delete, Export and
//! Import on the selected row through the controller's `manage_profile`.
//! Each button's state comes from `manage_state`, read from a later loop
//! turn, since the controller is borrowed while it renders.

use std::cell::Cell;
use std::rc::Rc;

use qconvoy_app::catalog;
use qconvoy_app::keymap::CommandId;

use crate::form::{self, Dialog};
use crate::frame::{Frame, FrameController};
use crate::sys::controls::{self, Kind};
use crate::sys::{Event, Handler, Hwnd};

const BUTTONS: [(CommandId, &str); 4] = [
    (CommandId::RenameProfile, catalog::MANAGE_RENAME),
    (CommandId::DeleteProfile, catalog::MANAGE_DELETE),
    (CommandId::ExportProfile, catalog::MANAGE_EXPORT),
    (CommandId::ImportProfile, catalog::MANAGE_IMPORT),
];

/// The open Manage Profiles dialog.
pub struct Manage<C: FrameController> {
    d: Dialog,
    frame: std::rc::Weak<Frame<C>>,
    list: Hwnd,
    buttons: Vec<(CommandId, Hwnd)>,
    refresh_due: Cell<bool>,
}

impl<C: FrameController> Manage<C> {
    /// The dialog window.
    pub fn hwnd(&self) -> Hwnd {
        self.d.hwnd
    }

    fn index(&self) -> Option<usize> {
        let n = self.frame.upgrade().map_or(0, |f| f.names.borrow().len());
        controls::selected_item(self.list).filter(|i| *i < n)
    }

    /// Renders each button's state from the controller.
    pub fn refresh(&self) {
        self.refresh_due.set(false);
        let Some(frame) = self.frame.upgrade() else {
            return;
        };
        let index = self.index();
        for (id, b) in &self.buttons {
            let Some(state) = frame.shell.read(|c| c.manage_state(*id, index)) else {
                b.enable(false);
                schedule_refresh(&frame);
                continue;
            };
            b.enable(state.is_ok());
            let tip = match state {
                Ok(()) => qconvoy_app::keymap::display(catalog::command(*id)),
                Err(r) => catalog::reason(r).to_string(),
            };
            self.d.tips.set(*b, &tip);
        }
    }
}

/// Opens Manage Profiles over the main window.
pub fn open<C: FrameController>(frame: &Rc<Frame<C>>) {
    if let Some(m) = frame
        .manage
        .borrow()
        .as_ref()
        .and_then(std::rc::Weak::upgrade)
        && !m.d.closed()
    {
        m.d.hwnd.activate();
        return;
    }
    let d = Dialog::new(frame.window, catalog::MANAGE_TITLE, false, frame.look());
    let label = d.add(Kind::Label, 99, catalog::MANAGE_TITLE);
    let list = d.add(Kind::List, 100, "");
    let buttons: Vec<(CommandId, Hwnd)> = (101u16..)
        .zip(BUTTONS)
        .map(|(i, (id, text))| (id, d.add(Kind::Button, i, text)))
        .collect();
    let close = d.add(Kind::DefaultButton, form::OK, catalog::CLOSE);
    let names = frame.names.borrow().clone();
    controls::set_items(list, &names, (!names.is_empty()).then_some(0));
    let m = Rc::new(Manage {
        d,
        frame: Rc::downgrade(frame),
        list,
        buttons,
        refresh_due: Cell::new(false),
    });
    m.d.route(m.clone());
    let mm = m.d.m;
    let w = m.d.width(70);
    let bw = BUTTONS
        .iter()
        .map(|(_, t)| mm.button(m.d.hwnd, &m.d.font, t, false))
        .max()
        .unwrap_or(80);
    let list_h = mm.line.saturating_mul(6);
    let x = mm.pad;
    let lw = w
        .saturating_sub(bw)
        .saturating_sub(mm.pad.saturating_mul(2))
        .saturating_sub(mm.gap);
    crate::layout::label(label, x, mm.pad, lw, &mm);
    let top = mm.pad.saturating_add(mm.line);
    list.place(crate::sys::Rect {
        x,
        y: top,
        w: lw,
        h: list_h,
    });
    let bx = x.saturating_add(lw).saturating_add(mm.gap);
    for (i, (_, b)) in (0i32..).zip(&m.buttons) {
        let y = top.saturating_add(i.saturating_mul(mm.line.saturating_add(mm.gap / 2)));
        b.place(crate::sys::Rect {
            x: bx,
            y,
            w: bw,
            h: mm.line,
        });
    }
    let y = top.saturating_add(list_h).saturating_add(mm.gap);
    crate::layout::row(
        &m.d.buttons(&[(close, catalog::CLOSE)]),
        x,
        y,
        w.saturating_sub(mm.pad.saturating_mul(2)),
        mm.line,
        mm.gap,
    );
    let h = y.saturating_add(mm.line).saturating_add(mm.pad);
    *frame.manage.borrow_mut() = Some(Rc::downgrade(&m));
    m.refresh();
    m.d.show(w, h, list);
    frame.opened(m.d.hwnd);
}

/// The profile names changed: the open dialog lists them again.
pub fn names_changed<C: FrameController>(frame: &Rc<Frame<C>>) {
    let Some(m) = frame
        .manage
        .borrow()
        .as_ref()
        .and_then(std::rc::Weak::upgrade)
    else {
        return;
    };
    let names = frame.names.borrow().clone();
    let keep = m
        .index()
        .filter(|i| *i < names.len())
        .or((!names.is_empty()).then_some(0));
    controls::set_items(m.list, &names, keep);
    schedule_refresh(frame);
}

/// Renders the open dialog's buttons from a later loop turn.
pub fn schedule_refresh<C: FrameController>(frame: &Rc<Frame<C>>) {
    let Some(m) = frame
        .manage
        .borrow()
        .as_ref()
        .and_then(std::rc::Weak::upgrade)
    else {
        return;
    };
    if m.refresh_due.replace(true) {
        return;
    }
    let weak = Rc::downgrade(&m);
    frame.defer(
        "manage-refresh",
        Box::new(move || {
            if let Some(m) = weak.upgrade() {
                m.refresh();
            }
        }),
    );
}

impl<C: FrameController> Handler for Manage<C> {
    fn event(&self, _: Hwnd, event: Event<'_>) -> Option<isize> {
        match event {
            Event::Command { control, code, .. } if control == self.list => {
                if code == controls::LIST_CHANGED {
                    self.refresh();
                }
                Some(0)
            }
            Event::Command { control, code, .. }
                if code == controls::CLICKED && self.buttons.iter().any(|(_, b)| *b == control) =>
            {
                let id = self
                    .buttons
                    .iter()
                    .find(|(_, b)| *b == control)
                    .map(|(id, _)| *id);
                if let (Some(id), Some(frame)) = (id, self.frame.upgrade()) {
                    let index = self.index().unwrap_or(0);
                    frame
                        .shell
                        .with("manage-profile", |c| c.manage_profile(index, id));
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
            Event::Destroy => {
                if let Some(f) = self.frame.upgrade() {
                    f.manage.borrow_mut().take();
                }
                self.d.common(&event)
            }
            other => self.d.common(&other),
        }
    }
}
