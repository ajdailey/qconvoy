//! View > Command Palette: a filter field over the controller's entries.
//! The first row is selected; Up and Down move from the field, Enter or a
//! double click runs the row. A disabled entry is gray, shows its reason as
//! its tooltip and does not run.

use std::cell::RefCell;
use std::rc::Rc;

use qconvoy_app::catalog;
use qconvoy_app::palette::{self, Entry, Target};

use crate::form::{self, Dialog};
use crate::frame::{Frame, FrameController};
use crate::layout::Width;
use crate::sys::controls::{self, Column, DRAW_DEFAULT, DRAW_ROWS, Kind};
use crate::sys::{Event, Handler, Hwnd, Notify};
use crate::theme::Current;

const VK_UP: u16 = 0x26;
const VK_DOWN: u16 = 0x28;

struct Palette {
    d: Dialog,
    label: Hwnd,
    filter: Hwnd,
    table: Hwnd,
    entries: Rc<dyn Fn() -> Vec<Entry>>,
    chosen: Rc<dyn Fn(Target)>,
    shown: RefCell<Vec<Entry>>,
    current: Current,
}

/// Opens the palette over the main window.
pub fn command_palette<C: FrameController>(
    frame: &Rc<Frame<C>>,
    entries: Rc<dyn Fn() -> Vec<Entry>>,
    chosen: Rc<dyn Fn(Target)>,
) {
    let d = Dialog::new(frame.window, catalog::PALETTE_TITLE, true, frame.look());
    let label = d.add(Kind::Label, 99, catalog::PALETTE_TITLE);
    let filter = d.add(Kind::Edit, 100, "");
    controls::set_cue(filter, catalog::PALETTE_PROMPT);
    let table = d.add(Kind::Table, 101, catalog::PALETTE_TITLE);
    let all = entries();
    let keys_w = all
        .iter()
        .filter_map(|e| e.keys.as_deref())
        .map(|k| d.m.label(d.hwnd, &d.font, k))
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
                width: d.m.text.saturating_mul(7),
            },
            Column {
                title: catalog::COLUMN_KEYS,
                width: keys_w,
            },
        ],
    );
    let p = Rc::new(Palette {
        d,
        label,
        filter,
        table,
        entries,
        chosen,
        shown: RefCell::new(all),
        current: frame.current.clone(),
    });
    p.d.route(p.clone());
    p.refilter();
    let w = p.d.width(70);
    let h = p.d.height(p.d.m.text.saturating_mul(30));
    p.layout(w, h);
    p.d.show(w, h, filter);
    frame.opened(p.d.hwnd);
}

impl Palette {
    fn layout(&self, w: i32, h: i32) {
        let m = self.d.m;
        // The label names the field for a screen reader; the cue shows it.
        self.label.place(crate::sys::Rect::default());
        let table = h
            .saturating_sub(m.line)
            .saturating_sub(m.pad.saturating_mul(2))
            .saturating_sub(m.gap);
        self.d.lay(
            w,
            &[
                (vec![(self.filter, Width::Fill)], m.line),
                (vec![(self.table, Width::Fill)], table),
            ],
        );
    }

    fn refilter(&self) {
        let shown = palette::filter(&(self.entries)(), &self.filter.text());
        let n = shown.len();
        *self.shown.borrow_mut() = shown;
        controls::set_count(self.table, n);
        if n > 0 {
            controls::focus_row(self.table, 0);
        }
    }

    fn step(&self, down: bool) {
        let n = self.shown.borrow().len();
        if n == 0 {
            return;
        }
        let at = controls::focused_row(self.table).unwrap_or(0);
        let next = if down {
            at.saturating_add(1).min(n.saturating_sub(1))
        } else {
            at.saturating_sub(1)
        };
        controls::focus_row(self.table, next);
    }

    fn run_selected(&self) {
        let at = controls::selected_rows(self.table).first().copied();
        let entry = at.and_then(|i| self.shown.borrow().get(i).cloned());
        let Some(entry) = entry else { return };
        if entry.enabled.is_err() {
            return;
        }
        self.d.close();
        (self.chosen)(entry.target);
    }
}

impl Handler for Palette {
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
            Event::Key { from, vk, .. }
                if from == self.filter && (vk == VK_UP || vk == VK_DOWN) =>
            {
                self.step(vk == VK_DOWN);
                Some(0)
            }
            Event::Notify { what, .. } => match what {
                Notify::ListText {
                    item,
                    column,
                    mut slot,
                } => {
                    if let Some(e) = self.shown.borrow().get(item) {
                        let text = match column {
                            0 => e.name.as_str(),
                            1 => e.group.as_str(),
                            _ => e.keys.as_deref().unwrap_or(""),
                        };
                        slot.set(text);
                    }
                    Some(0)
                }
                Notify::ListTip { item, mut slot } => {
                    if let Some(e) = self.shown.borrow().get(item) {
                        let tip = match e.enabled {
                            Err(r) => catalog::reason(r).to_string(),
                            Ok(()) => e
                                .keys
                                .clone()
                                .map_or(e.name.clone(), |k| format!("{} ({k})", e.name)),
                        };
                        slot.set(&tip);
                    }
                    Some(0)
                }
                Notify::ListDraw(mut draw) => match draw.row() {
                    None => Some(DRAW_ROWS),
                    Some(row) => {
                        if self
                            .shown
                            .borrow()
                            .get(row)
                            .is_some_and(|e| e.enabled.is_err())
                        {
                            draw.set_text_color(self.current.palette().dim_text());
                        }
                        Some(DRAW_DEFAULT)
                    }
                },
                Notify::ListActivate => {
                    self.run_selected();
                    Some(0)
                }
                _ => None,
            },
            Event::Command { id: form::OK, .. } => {
                self.run_selected();
                Some(0)
            }
            Event::Command {
                id: form::CANCEL, ..
            }
            | Event::Close => {
                self.d.close();
                Some(0)
            }
            other => self.d.common(&other),
        }
    }
}
