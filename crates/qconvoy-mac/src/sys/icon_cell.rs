//! The cell of a button with an icon. In Dark with Increase Contrast, AppKit
//! draws the template image of a disabled button almost black (measured at
//! 1.7:1 on macOS 15), whatever the image's color or the button's
//! `contentTintColor`.

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject};
use objc2::{MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{
    NSActionCell, NSButton, NSButtonCell, NSCell, NSColor, NSCompositingOperation, NSImage,
    NSRectFillUsingOperation, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::{is_dark, mtm};

define_class!(
    // SAFETY: NSButtonCell has no subclassing requirements, and a cell AppKit
    // copies has no ivars to copy; no Drop.
    #[unsafe(super(NSButtonCell, NSActionCell, NSCell, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "QConvoyIconCell"]
    /// A button cell that draws a disabled template image in Dark in the color
    /// of disabled text.
    struct IconCell;

    impl IconCell {
        #[unsafe(method(drawImage:withFrame:inView:))]
        fn draw_image(&self, image: Option<&NSImage>, frame: NSRect, view: &NSView) {
            // macOS 15 passes nil for a button without an image.
            let own = image.filter(|i| !self.isEnabled() && i.isTemplate() && is_dark(view));
            let Some(image) = own else {
                // SAFETY: the superclass's implementation with its own
                // arguments.
                let _: () = unsafe {
                    msg_send![super(self), drawImage: image, withFrame: frame, inView: view]
                };
                return;
            };
            let whole = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0));
            // SAFETY: an empty source rectangle is the whole image, and there
            // are no hints.
            unsafe {
                inked(image).drawInRect_fromRect_operation_fraction_respectFlipped_hints(
                    frame,
                    whole,
                    NSCompositingOperation::SourceOver,
                    1.0,
                    true,
                    None,
                );
            }
        }
    }
);

/// `image` in the color of disabled text, resolved when it is drawn.
fn inked(image: &NSImage) -> Retained<NSImage> {
    let size = image.size();
    let image = image.retain();
    let handler = RcBlock::new(move |rect: NSRect| -> Bool {
        image.drawInRect(rect);
        NSColor::disabledControlTextColor().set();
        NSRectFillUsingOperation(rect, NSCompositingOperation::SourceIn);
        Bool::YES
    });
    NSImage::imageWithSize_flipped_drawingHandler(size, true, &handler)
}

/// A button whose icon, a template image, stays as visible as its text while
/// the button is disabled. Set its type, bezel, title and image afterwards.
pub fn icon_button() -> Retained<NSButton> {
    let button = NSButton::new(mtm());
    // SAFETY: `init` of a cell takes no argument and returns the cell.
    let cell: Retained<IconCell> = unsafe { msg_send![IconCell::alloc(mtm()), init] };
    button.setCell(Some(&cell));
    button
}
