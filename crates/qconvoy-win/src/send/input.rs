//! The Send window's input: field edits, buttons, the tabs, the table's
//! selection, keys, context menu and row drag, and the custom draw of its
//! progress bars and drop line.

use std::rc::Rc;

use qconvoy_app::keymap::CommandId;

use super::{App, drag};
use crate::menus;
use crate::sys::controls::{self, Stage};
use crate::sys::window;
use crate::sys::{Event, Handler, Hwnd, Notify, rows};

const VK_ESCAPE: u16 = 0x1B;
/// The command `IsDialogMessageW` sends for Escape.
const IDCANCEL: u16 = 2;

impl App {
    fn control_command(self: &Rc<Self>, control: Hwnd, code: u16) -> Option<isize> {
        let w = &self.w;
        let shell = &self.frame.shell;
        if control == w.host && code == controls::EDIT_CHANGED {
            let text = w.host.text();
            shell.with("host-changed", |c| c.set_host(&text));
        } else if control == w.port && code == controls::EDIT_CHANGED {
            let text = w.port.text();
            shell.with("port-changed", |c| c.set_port(&text));
        } else if control == w.text && code == controls::EDIT_CHANGED {
            let len = w.text.text().len();
            shell.with("text-changed", |c| c.set_text_length(len));
        } else if control == w.sessions && code == controls::COMBO_CHANGED {
            if let Some(i) = controls::selected_item(w.sessions) {
                let n = u8::try_from(i.saturating_add(1)).unwrap_or(1);
                shell.with("sessions-changed", |c| c.set_sessions(n));
            }
        } else if code != controls::CLICKED {
            return None;
        } else if control == w.browse {
            shell.with("browse-key", |c| c.browse_key());
        } else {
            let id = [
                (w.show_key, CommandId::ShowKey),
                (w.enter_key, CommandId::EnterKey),
                (w.add_files, CommandId::AddFiles),
                (w.add_folder, CommandId::AddFolder),
                (w.remove, CommandId::RemoveSelected),
                (w.delete, CommandId::DeleteRows),
                (w.queue_text, CommandId::QueueText),
                (w.copy_details, CommandId::CopyDetails),
                (w.test, CommandId::TestConnection),
                (w.send, CommandId::Send),
                (w.cancel, CommandId::Cancel),
            ]
            .iter()
            .find(|(b, _)| *b == control)
            .map(|(_, id)| *id)?;
            self.run_command(id);
        }
        Some(0)
    }

    fn table_notify(self: &Rc<Self>, what: Notify<'_>) -> Option<isize> {
        match what {
            Notify::ListText {
                item,
                column,
                mut slot,
            } => {
                if let Some(text) = self.cell(item, column) {
                    slot.set(&text);
                }
                Some(0)
            }
            Notify::ListSelection => {
                self.selection_changed();
                Some(0)
            }
            Notify::BeginDrag { item } => {
                self.drag.begin(self, item);
                Some(0)
            }
            Notify::ListDraw(mut draw) => Some(match draw.stage() {
                Stage::Before => controls::DRAW_ROWS_AND_AFTER,
                Stage::Row(_) => controls::DRAW_CELLS,
                Stage::Cell { column, .. } if column == drag::PROGRESS => controls::DRAW_AFTER,
                Stage::CellDone { row, column } if column == drag::PROGRESS => {
                    drag::draw_progress(self, &mut draw, row);
                    controls::DRAW_DEFAULT
                }
                Stage::After => {
                    self.drag.draw_line(self, &mut draw);
                    controls::DRAW_DEFAULT
                }
                _ => controls::DRAW_DEFAULT,
            }),
            _ => None,
        }
    }
}

impl Handler for App {
    fn event(&self, hwnd: Hwnd, event: Event<'_>) -> Option<isize> {
        // The window owns this handler; the frame's methods take an Rc.
        let me = self.me()?;
        match event {
            Event::Size => {
                let (w, h) = hwnd.client_size();
                self.frame
                    .shell
                    .run("layout", || self.w.layout(&self.frame, w, h));
                Some(0)
            }
            Event::MinSize => {
                let (w, h) = self.w.min_size(&self.frame);
                Some(window::min_size(w, h))
            }
            Event::Command {
                id: IDCANCEL,
                control,
                ..
            } if control.is_none() && self.drag.active() => {
                self.drag.cancel(&me);
                Some(0)
            }
            Event::Command { control, code, .. }
                if !control.is_none()
                    && control != self.frame.profiles
                    && control != self.frame.warning =>
            {
                me.control_command(control, code)
            }
            Event::Notify { from, what } if from == self.w.table => me.table_notify(what),
            Event::Notify {
                from,
                what: Notify::TabChanged,
            } if from == self.w.tabs => {
                self.w.show_tab(rows::selected_tab(self.w.tabs));
                Some(0)
            }
            Event::Mouse { x, y, up } if self.drag.active() => {
                if up {
                    self.drag.finish(&me, x, y);
                } else {
                    self.drag.moved(&me, x, y);
                }
                Some(0)
            }
            Event::CaptureLost if self.drag.active() => {
                self.drag.cancel(&me);
                Some(0)
            }
            Event::Timer(drag::SCROLL_TIMER) => {
                self.drag.scroll_tick(&me);
                Some(0)
            }
            Event::Key { from, vk, mods } if from == self.w.table => {
                if vk == VK_ESCAPE && self.drag.active() {
                    self.drag.cancel(&me);
                    return Some(0);
                }
                if mods.ctrl && !mods.shift && !mods.alt && vk == u16::from(b'A') {
                    controls::select_all_rows(self.w.table);
                    return Some(0);
                }
                let id = menus::table_command(
                    &self.frame.commands,
                    vk,
                    mods.ctrl,
                    mods.shift,
                    mods.alt,
                )?;
                self.run_command(id);
                Some(0)
            }
            Event::ContextMenu { from, at } if from == self.w.table => {
                self.table_menu(at);
                Some(0)
            }
            Event::Destroy => {
                for target in drag::target_windows(self) {
                    crate::sys::droptarget::revoke(target);
                }
                self.frame.event(hwnd, Event::Destroy)
            }
            other => self.frame.event(hwnd, other),
        }
    }
}
