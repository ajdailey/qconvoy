//! The action target and the delegates: application, window, text field
//! and text view. Each forwards to Rust callbacks in its ivars.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, Sel};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSApplicationDelegate, NSApplicationTerminateReply, NSControl,
    NSControlTextEditingDelegate, NSTextDelegate, NSTextFieldDelegate, NSTextView,
    NSTextViewDelegate, NSWindow, NSWindowDelegate,
};
use objc2_foundation::{NSInteger, NSNotification};

use super::{Hook, call, mtm};

/// The receiver of `act:` from controls and menu items.
pub struct TargetIvars {
    act: Box<dyn Fn(isize)>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "QConvoyTarget"]
    #[ivars = TargetIvars]
    /// The target of controls and menu items: `act:` calls back with the
    /// sender's tag.
    pub struct Target;

    impl Target {
        // SAFETY: the action signature `- (void)act:(id)sender`.
        #[unsafe(method(act:))]
        fn act(&self, sender: Option<&AnyObject>) {
            // SAFETY: every sender is an NSControl or an NSMenuItem, both of
            // which answer `tag`.
            let tag: NSInteger = sender.map_or(0, |s| unsafe { msg_send![s, tag] });
            (self.ivars().act)(tag);
        }
    }

    // SAFETY: no requirements.
    unsafe impl NSObjectProtocol for Target {}
);

impl Target {
    /// A target calling `act` with the sender's tag.
    pub fn new(act: impl Fn(isize) + 'static) -> Retained<Target> {
        let this = Target::alloc(mtm()).set_ivars(TargetIvars { act: Box::new(act) });
        // SAFETY: NSObject's `init`.
        unsafe { msg_send![super(this), init] }
    }
}

/// The application delegate's callbacks.
pub struct AppIvars {
    terminate: Hook,
    launched: Hook,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "QConvoyAppDelegate"]
    #[ivars = AppIvars]
    /// The application delegate.
    pub struct AppDelegate;

    // SAFETY: no requirements.
    unsafe impl NSObjectProtocol for AppDelegate {}

    // SAFETY: the signatures match the protocol.
    unsafe impl NSApplicationDelegate for AppDelegate {
        /// A Quit from the Dock, a logout or a shutdown: the ordered quit
        /// runs first, then AppKit ends the process. Canceling would
        /// cancel a logout.
        #[unsafe(method(applicationShouldTerminate:))]
        fn should_terminate(&self, _app: &NSApplication) -> NSApplicationTerminateReply {
            call(&self.ivars().terminate);
            NSApplicationTerminateReply::TerminateNow
        }

        /// The run loop started; activation before this point does not
        /// bring a program a terminal started forward.
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn launched(&self, _note: &NSNotification) {
            call(&self.ivars().launched);
        }

        #[unsafe(method(applicationSupportsSecureRestorableState:))]
        fn secure_restore(&self, _app: &NSApplication) -> bool {
            true
        }
    }
);

impl AppDelegate {
    /// A delegate running `terminate` when AppKit asks to terminate and
    /// `launched` once the application finished launching.
    pub fn new(
        terminate: impl Fn() + 'static,
        launched: impl Fn() + 'static,
    ) -> Retained<AppDelegate> {
        let this = AppDelegate::alloc(mtm()).set_ivars(AppIvars {
            terminate: RefCell::new(Some(Box::new(terminate))),
            launched: RefCell::new(Some(Box::new(launched))),
        });
        // SAFETY: NSObject's `init`.
        unsafe { msg_send![super(this), init] }
    }
}

/// A window delegate's callbacks.
pub struct WindowIvars {
    close: Box<dyn Fn() -> bool>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "QConvoyWindowDelegate"]
    #[ivars = WindowIvars]
    /// A window delegate asking a callback whether the window closes.
    pub struct WindowDelegate;

    // SAFETY: no requirements.
    unsafe impl NSObjectProtocol for WindowDelegate {}

    // SAFETY: the signature matches the protocol.
    unsafe impl NSWindowDelegate for WindowDelegate {
        #[unsafe(method(windowShouldClose:))]
        fn should_close(&self, _window: &NSWindow) -> bool {
            (self.ivars().close)()
        }
    }
);

impl WindowDelegate {
    /// A delegate asking `close` whether the window closes.
    pub fn new(close: impl Fn() -> bool + 'static) -> Retained<WindowDelegate> {
        let this = WindowDelegate::alloc(mtm()).set_ivars(WindowIvars {
            close: Box::new(close),
        });
        // SAFETY: NSObject's `init`.
        unsafe { msg_send![super(this), init] }
    }
}

/// A field editor command: the field's tag and the selector's name; true
/// when taken.
type Command = dyn Fn(isize, &str) -> bool;

/// A text field delegate's callbacks: an edit, and a command the field's
/// editor is about to run (`cancelOperation:`, `insertNewline:`,
/// `moveUp:`), which the callback takes by returning true.
pub struct FieldIvars {
    changed: Box<dyn Fn(isize)>,
    command: Box<Command>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "QConvoyFieldDelegate"]
    #[ivars = FieldIvars]
    /// A text field delegate.
    pub struct FieldDelegate;

    // SAFETY: no requirements.
    unsafe impl NSObjectProtocol for FieldDelegate {}

    // SAFETY: the signatures match the protocol.
    unsafe impl NSControlTextEditingDelegate for FieldDelegate {
        #[unsafe(method(controlTextDidChange:))]
        fn changed(&self, note: &NSNotification) {
            let tag = note
                .object()
                .and_then(|o| o.downcast::<NSControl>().ok())
                .map_or(0, |c| c.tag());
            (self.ivars().changed)(tag);
        }

        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn command(&self, control: &NSControl, _view: &NSTextView, sel: Sel) -> bool {
            (self.ivars().command)(control.tag(), sel.name().to_str().unwrap_or(""))
        }
    }

    // SAFETY: no requirements beyond the editing delegate's.
    unsafe impl NSTextFieldDelegate for FieldDelegate {}
);

impl FieldDelegate {
    /// A delegate calling `changed` with the field's tag after each edit,
    /// and `command` with the tag and the command's selector name.
    pub fn new(
        changed: impl Fn(isize) + 'static,
        command: impl Fn(isize, &str) -> bool + 'static,
    ) -> Retained<FieldDelegate> {
        let this = FieldDelegate::alloc(mtm()).set_ivars(FieldIvars {
            changed: Box::new(changed),
            command: Box::new(command),
        });
        // SAFETY: NSObject's `init`.
        unsafe { msg_send![super(this), init] }
    }
}

/// A text view delegate's callbacks: an edit, and a command the view is
/// about to run (`insertNewline:`), which the callback takes by returning
/// true.
pub struct TextIvars {
    changed: Box<dyn Fn()>,
    command: Box<dyn Fn(&str) -> bool>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "QConvoyTextDelegate"]
    #[ivars = TextIvars]
    /// A text view delegate calling back after each edit.
    pub struct TextDelegate;

    // SAFETY: no requirements.
    unsafe impl NSObjectProtocol for TextDelegate {}

    // SAFETY: the signature matches the protocol.
    unsafe impl NSTextDelegate for TextDelegate {
        #[unsafe(method(textDidChange:))]
        fn changed(&self, _note: &NSNotification) {
            (self.ivars().changed)();
        }
    }

    // SAFETY: the signature matches the protocol.
    unsafe impl NSTextViewDelegate for TextDelegate {
        #[unsafe(method(textView:doCommandBySelector:))]
        fn command(&self, _view: &NSTextView, sel: Sel) -> bool {
            (self.ivars().command)(sel.name().to_str().unwrap_or(""))
        }
    }
);

impl TextDelegate {
    /// A delegate calling `changed` after each edit.
    pub fn new(changed: impl Fn() + 'static) -> Retained<TextDelegate> {
        TextDelegate::with_command(changed, |_| false)
    }

    /// A delegate calling `changed` after each edit and `command` with the
    /// name of each command the view is about to run.
    pub fn with_command(
        changed: impl Fn() + 'static,
        command: impl Fn(&str) -> bool + 'static,
    ) -> Retained<TextDelegate> {
        let this = TextDelegate::alloc(mtm()).set_ivars(TextIvars {
            changed: Box::new(changed),
            command: Box::new(command),
        });
        // SAFETY: NSObject's `init`.
        unsafe { msg_send![super(this), init] }
    }
}
