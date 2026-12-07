//! The key field's drop target, the same in both programs: the first file
//! dropped while the field is enabled goes to the controller's
//! `set_key_file`, as a Browse answer does, and is read there on a worker.

use std::path::PathBuf;
use std::rc::{Rc, Weak};

use crate::frame::{Frame, FrameController};
use crate::sys::Hwnd;
use crate::sys::droptarget::DropHandler;

/// The drop handler of a program's key field.
pub struct KeyDrop<C: FrameController> {
    frame: Weak<Frame<C>>,
    field: Hwnd,
}

impl<C: FrameController> KeyDrop<C> {
    /// The handler for `field`, the key field of `frame`'s window.
    pub fn new(frame: &Rc<Frame<C>>, field: Hwnd) -> Rc<KeyDrop<C>> {
        Rc::new(KeyDrop {
            frame: Rc::downgrade(frame),
            field,
        })
    }
}

impl<C: FrameController> DropHandler for KeyDrop<C> {
    fn over(&self, _x: i32, _y: i32) -> bool {
        self.frame.upgrade().is_some() && self.field.enabled()
    }

    fn leave(&self) {}

    fn dropped(&self, paths: Vec<PathBuf>, _x: i32, _y: i32) {
        let Some(frame) = self.frame.upgrade() else {
            return;
        };
        // A render can disable the field after the last DragOver.
        let Some(path) = paths.into_iter().next().filter(|_| self.field.enabled()) else {
            return;
        };
        frame.shell.with("drop-key", |c| c.set_key_file(Some(path)));
    }
}
