//! The key field's drop target, the same in both programs: the first file
//! dropped while the field is sensitive goes to the controller's
//! `set_key_file`, as a Browse answer does, and is read there on a worker.

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{gdk, gio};

use crate::frame::{Frame, FrameController};

/// Makes `field`, the key field of `frame`'s window, take a dropped file.
pub fn connect<C: FrameController>(frame: &Rc<Frame<C>>, field: &gtk4::Entry) {
    let target = gtk4::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    let (weak, entry) = (Rc::downgrade(frame), field.downgrade());
    target.connect_drop(move |_, value, _, _| {
        let (Some(frame), Some(field), Ok(list)) = (
            weak.upgrade(),
            entry.upgrade(),
            value.get::<gdk::FileList>(),
        ) else {
            return false;
        };
        dropped(&frame, &field, &list)
    });
    field.add_controller(target);
}

/// Hands the first local file of `list` to the controller as the key file;
/// false when the list has none or `field` is insensitive.
pub fn dropped<C: FrameController>(
    frame: &Frame<C>,
    field: &gtk4::Entry,
    list: &gdk::FileList,
) -> bool {
    let Some(path) = list.files().iter().find_map(gio::File::path) else {
        return false;
    };
    if !field.is_sensitive() {
        return false;
    }
    frame.shell.with("drop-key", |c| c.set_key_file(Some(path)));
    true
}
