//! The key field's drop target, the same in both programs: the first file
//! dropped while the field is enabled goes to the controller's
//! `set_key_file`, as a Browse answer does, and is read there on a worker.

use std::rc::Rc;

use crate::frame::{Frame, FrameController};
use crate::sys::DropField;

/// Makes `field`, the key field of `frame`'s window, take a dropped file.
pub fn connect<C: FrameController>(frame: &Rc<Frame<C>>, field: &DropField) {
    let weak = Rc::downgrade(frame);
    field.on_drop(move |path| {
        if let Some(frame) = weak.upgrade() {
            frame.shell.with("drop-key", |c| c.set_key_file(Some(path)));
        }
    });
}
