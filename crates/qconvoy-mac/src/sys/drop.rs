//! Drops: the pasteboard types a drag carries, the files of a drop, and a
//! read-only text field that takes one dropped file.

use std::cell::RefCell;
use std::path::PathBuf;

use objc2::rc::Retained;
use objc2::runtime::{NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSControl, NSDragOperation, NSDraggingInfo, NSPasteboard, NSPasteboardType, NSResponder,
    NSTextField, NSView,
};
use objc2_foundation::{NSArray, NSCopying, NSRect, NSString, NSURL};

use super::mtm;

/// The private pasteboard type of a row dragged within a table.
pub fn row_type() -> Retained<NSPasteboardType> {
    NSString::from_str("io.github.ajdailey.qconvoy.row")
}

/// AppKit's pasteboard type of a file URL.
pub fn file_type() -> Retained<NSPasteboardType> {
    // SAFETY: AppKit's constant type name.
    unsafe { objc2_app_kit::NSPasteboardTypeFileURL }.copy()
}

/// The local paths of the file URLs on `board`, in order.
pub fn files(board: &NSPasteboard) -> Vec<PathBuf> {
    let kind = file_type();
    board
        .pasteboardItems()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.stringForType(&kind))
                .filter_map(|url| NSURL::URLWithString(&url))
                .filter_map(|url| url.to_file_path())
                .collect()
        })
        .unwrap_or_default()
}

/// A dropped file's callback.
type OnFile = dyn Fn(PathBuf);

/// The drop field's callback.
#[derive(Default)]
pub struct DropIvars {
    dropped: RefCell<Option<Box<OnFile>>>,
}

define_class!(
    // SAFETY: NSTextField has no subclassing requirements; no Drop.
    #[unsafe(super(NSTextField, NSControl, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "QConvoyDropField"]
    #[ivars = DropIvars]
    /// A text field that takes the first file of a drop while enabled.
    pub struct DropField;

    impl DropField {
        #[unsafe(method(draggingEntered:))]
        fn entered(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            self.operation(info)
        }

        #[unsafe(method(draggingUpdated:))]
        fn updated(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            self.operation(info)
        }

        #[unsafe(method(performDragOperation:))]
        fn perform(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            match files(&info.draggingPasteboard()).into_iter().next() {
                Some(path) if self.isEnabled() => self.drop_file(path),
                _ => false,
            }
        }
    }
);

impl DropField {
    /// A field taking dropped files; set its callback with
    /// [`DropField::on_drop`].
    pub fn new() -> Retained<DropField> {
        let this = DropField::alloc(mtm()).set_ivars(DropIvars::default());
        // SAFETY: NSTextField's `initWithFrame:`.
        let f: Retained<DropField> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        f.registerForDraggedTypes(&NSArray::from_retained_slice(&[file_type()]));
        f
    }

    /// Runs `f` with the first file of each drop.
    pub fn on_drop(&self, f: impl Fn(PathBuf) + 'static) {
        *self.ivars().dropped.borrow_mut() = Some(Box::new(f));
    }

    /// Runs the callback as a drop of `path` does; true when one is set.
    pub fn drop_file(&self, path: PathBuf) -> bool {
        match self.ivars().dropped.borrow().as_ref() {
            Some(f) => {
                f(path);
                true
            }
            None => false,
        }
    }

    fn operation(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
        if self.isEnabled() && !files(&info.draggingPasteboard()).is_empty() {
            NSDragOperation::Copy
        } else {
            NSDragOperation::None
        }
    }

    /// The field as an `NSTextField`.
    pub fn field(&self) -> &NSTextField {
        self
    }
}
