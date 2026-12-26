//! The views and windows: a flipped content view and a dialog window that
//! closes on Escape.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSResponder, NSView, NSWindow};
use objc2_foundation::{NSRect, NSSize};

use super::{Hook, call, mtm};

/// The flipped view's callbacks.
#[derive(Default)]
pub struct FlippedIvars {
    layout: Hook,
    appearance: Hook,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements; no Drop.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "QConvoyFlipped"]
    #[ivars = FlippedIvars]
    /// A view with y down that calls back on resize and on an appearance
    /// change.
    pub struct Flipped;

    impl Flipped {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool {
            true
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            // SAFETY: NSView's `setFrameSize:`.
            let _: () = unsafe { msg_send![super(self), setFrameSize: size] };
            call(&self.ivars().layout);
        }

        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn appearance_changed(&self) {
            // SAFETY: NSView's method of the same name.
            let _: () = unsafe { msg_send![super(self), viewDidChangeEffectiveAppearance] };
            call(&self.ivars().appearance);
        }
    }
);

impl Flipped {
    /// A view with y down, for frames laid out top to bottom.
    pub fn new() -> Retained<Flipped> {
        let this = Flipped::alloc(mtm()).set_ivars(FlippedIvars::default());
        // SAFETY: NSView's `initWithFrame:`.
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] }
    }

    /// Runs `f` after each size change.
    pub fn on_layout(&self, f: impl Fn() + 'static) {
        *self.ivars().layout.borrow_mut() = Some(Box::new(f));
    }

    /// Runs `f` when the effective appearance changes.
    pub fn on_appearance(&self, f: impl Fn() + 'static) {
        *self.ivars().appearance.borrow_mut() = Some(Box::new(f));
    }

    /// The view as an `NSView`.
    pub fn view(&self) -> &NSView {
        self
    }
}

/// A dialog window's Escape callback.
#[derive(Default)]
pub struct PanelIvars {
    cancel: Hook,
}

define_class!(
    // SAFETY: NSWindow has no subclassing requirements; no Drop.
    #[unsafe(super(NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "QConvoyPanel"]
    #[ivars = PanelIvars]
    /// A dialog window that calls back on Escape.
    pub struct Panel;

    impl Panel {
        /// Escape when no control takes it.
        #[unsafe(method(cancelOperation:))]
        fn cancel(&self, _sender: Option<&AnyObject>) {
            call(&self.ivars().cancel);
        }

        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            true
        }
    }
);

impl Panel {
    /// A titled dialog window; `resizable` adds a resize edge.
    pub fn new(resizable: bool) -> Retained<Panel> {
        use objc2_app_kit::{NSBackingStoreType, NSWindowStyleMask};
        let mut style = NSWindowStyleMask::Titled;
        if resizable {
            style |= NSWindowStyleMask::Resizable;
        }
        let this = Panel::alloc(mtm()).set_ivars(PanelIvars::default());
        // SAFETY: NSWindow's designated initializer; the window is not
        // released on close (`keep_on_close`).
        let w: Retained<Panel> = unsafe {
            msg_send![super(this), initWithContentRect: NSRect::ZERO, styleMask: style, backing: NSBackingStoreType::Buffered, defer: false]
        };
        super::keep_on_close(&w);
        super::full_screen_role(&w, false);
        w
    }

    /// Runs `f` on Escape.
    pub fn on_cancel(&self, f: impl Fn() + 'static) {
        *self.ivars().cancel.borrow_mut() = Some(Box::new(f));
    }

    /// The window as an `NSWindow`.
    pub fn window(&self) -> &NSWindow {
        self
    }
}
