//! A text field's context menu: Cut, Copy, Paste and Select All with their
//! icons and keys. A right click opens it at the pointer; Shift+F10 and the
//! Menu key open it below the caret.

use std::rc::Rc;

use qconvoy_app::enablement::{Enabled, Reason};
use qconvoy_app::keymap::{CommandId, Program};

use crate::frame::{Frame, FrameController};
use crate::icons::Icons;
use crate::menus::{self, Commands};
use crate::sys::Hwnd;
use crate::sys::controls::{self, EditOp};

const ITEMS: [(CommandId, EditOp); 4] = [
    (CommandId::Cut, EditOp::Cut),
    (CommandId::Copy, EditOp::Copy),
    (CommandId::Paste, EditOp::Paste),
    (CommandId::SelectAll, EditOp::SelectAll),
];

/// The screen point a field's menu opens at: the right-click point, or
/// below the caret for the keyboard.
pub fn anchor(field: Hwnd, at: Option<(i32, i32)>) -> (i32, i32) {
    at.unwrap_or_else(|| {
        let (x, y) = controls::caret_point(field);
        field.to_screen(x, y)
    })
}

/// Opens the menu of `field` owned by `owner` and runs the item chosen.
pub fn show(icons: &Icons, owner: Hwnd, field: Hwnd, at: Option<(i32, i32)>) {
    // The clipboard commands are the same in both programs.
    let commands = Commands::new(Program::Receive);
    if Hwnd::focused() != field {
        field.focus();
    }
    let editable = !controls::read_only(field);
    let selected = controls::has_selection(field);
    let on = |b: bool| -> Enabled { if b { Ok(()) } else { Err(Reason::NoSelection) } };
    let states: Vec<_> = ITEMS
        .iter()
        .map(|(id, op)| {
            let enabled = match op {
                EditOp::Cut => editable && selected,
                EditOp::Copy => selected,
                EditOp::Paste => editable,
                EditOp::SelectAll => !field.text().is_empty(),
            };
            (*id, on(enabled), None)
        })
        .collect();
    let ids: Vec<CommandId> = ITEMS.iter().map(|(id, _)| *id).collect();
    let menu = menus::context(&commands, &ids, &states, icons);
    let (x, y) = anchor(field, at);
    let chosen = menu.track(owner, x, y).and_then(|id| commands.command(id));
    if let Some(op) = ITEMS
        .iter()
        .find(|(id, _)| Some(*id) == chosen)
        .map(|(_, op)| *op)
    {
        field.focus();
        controls::edit(field, op);
    }
}

/// Opens the menu of a main-window field.
pub fn open<C: FrameController>(frame: &Rc<Frame<C>>, field: Hwnd, at: Option<(i32, i32)>) {
    let icons = Rc::clone(&frame.ui.borrow().icons);
    show(&icons, frame.window, field, at);
}
