//! The Objective-C classes: an action target, delegates, a flipped content
//! view, a dialog window that closes on Escape, and the table every list
//! uses. Each forwards to Rust callbacks in its ivars.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, Sel};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSApplicationDelegate, NSApplicationTerminateReply, NSControl,
    NSControlTextEditingDelegate, NSEvent, NSEventModifierFlags, NSMenu, NSResponder,
    NSTableColumn, NSTableView, NSTableViewDataSource, NSTableViewDelegate, NSTextFieldDelegate,
    NSTextView, NSView, NSWindow, NSWindowDelegate,
};
use objc2_foundation::{NSIndexSet, NSInteger, NSNotification, NSRect, NSSize, NSString};

use super::mtm;

type Hook = RefCell<Option<Box<dyn Fn()>>>;

fn call(hook: &Hook) {
    if let Some(f) = hook.borrow().as_ref() {
        f();
    }
}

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

/// The application delegate's callback.
pub struct AppIvars {
    terminate: Hook,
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

        #[unsafe(method(applicationSupportsSecureRestorableState:))]
        fn secure_restore(&self, _app: &NSApplication) -> bool {
            true
        }
    }
);

impl AppDelegate {
    /// A delegate running `terminate` when AppKit asks to terminate.
    pub fn new(terminate: impl Fn() + 'static) -> Retained<AppDelegate> {
        let this = AppDelegate::alloc(mtm()).set_ivars(AppIvars {
            terminate: RefCell::new(Some(Box::new(terminate))),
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

/// A key press as the table's callback sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyPress {
    /// The key's character without modifiers (function keys in AppKit's
    /// private-use range).
    pub key: char,
    /// Shift.
    pub shift: bool,
    /// Command.
    pub command: bool,
    /// Option.
    pub option: bool,
    /// Control.
    pub control: bool,
}

impl KeyPress {
    /// The press of `event`, if it has a character.
    pub fn of(event: &NSEvent) -> Option<KeyPress> {
        let key = super::key_char(event)?;
        let flags = event.modifierFlags();
        Some(KeyPress {
            key,
            shift: flags.contains(NSEventModifierFlags::Shift),
            command: flags.contains(NSEventModifierFlags::Command),
            option: flags.contains(NSEventModifierFlags::Option),
            control: flags.contains(NSEventModifierFlags::Control),
        })
    }
}

/// A cell's tooltip by row and column.
pub type CellTip = dyn Fn(usize, usize) -> Option<String>;

/// A table's callbacks.
#[derive(Default)]
pub struct TableHooks {
    /// The number of rows.
    pub count: Option<Box<dyn Fn() -> usize>>,
    /// The text of a cell: row, column.
    pub cell: Option<Box<dyn Fn(usize, usize) -> String>>,
    /// The selection changed.
    pub selected: Option<Box<dyn Fn()>>,
    /// A key press; true when taken.
    pub key: Option<Box<dyn Fn(KeyPress) -> bool>>,
    /// The row menu requested from the keyboard or VoiceOver.
    pub menu: Option<Box<dyn Fn()>>,
    /// A double click on a row.
    pub activated: Option<Box<dyn Fn()>>,
    /// The disabled state of a row, drawn dimmed.
    pub dimmed: Option<Box<dyn Fn(usize) -> bool>>,
    /// A cell's tooltip: row, column.
    pub tip: Option<Box<CellTip>>,
}

define_class!(
    // SAFETY: NSTableView has no subclassing requirements; no Drop.
    #[unsafe(super(NSTableView, NSControl, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "QConvoyTable"]
    #[ivars = RefCell<TableHooks>]
    /// A table that is its own data source and delegate.
    pub struct Table;

    impl Table {
        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let taken = KeyPress::of(event).is_some_and(|k| {
                self.ivars().borrow().key.as_ref().is_some_and(|f| f(k))
            });
            if !taken {
                // SAFETY: NSTableView's `keyDown:`.
                let _: () = unsafe { msg_send![super(self), keyDown: event] };
            }
        }

        /// A right click selects the row under the pointer first, unless it
        /// is already selected.
        #[unsafe(method_id(menuForEvent:))]
        fn menu_for_event(&self, event: &NSEvent) -> Option<Retained<NSMenu>> {
            let at = self.convertPoint_fromView(event.locationInWindow(), None);
            let row = self.rowAtPoint(at);
            if row >= 0 && !self.isRowSelected(row) {
                let rows = NSIndexSet::indexSetWithIndex(row.unsigned_abs());
                self.selectRowIndexes_byExtendingSelection(&rows, false);
            }
            self.menu()
        }

        #[unsafe(method(accessibilityPerformShowMenu))]
        fn show_menu(&self) -> bool {
            let hooks = self.ivars().borrow();
            match hooks.menu.as_ref() {
                Some(f) => {
                    f();
                    true
                }
                None => false,
            }
        }

        #[unsafe(method(qconvoyDoubleClick:))]
        fn double_click(&self, _sender: Option<&AnyObject>) {
            if self.clickedRow() >= 0
                && let Some(f) = self.ivars().borrow().activated.as_ref()
            {
                f();
            }
        }
    }

    // SAFETY: no requirements.
    unsafe impl NSObjectProtocol for Table {}

    // SAFETY: the signatures match the protocol.
    unsafe impl NSTableViewDataSource for Table {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn rows(&self, _table: &NSTableView) -> NSInteger {
            let n = self.ivars().borrow().count.as_ref().map_or(0, |f| f());
            NSInteger::try_from(n).unwrap_or(NSInteger::MAX)
        }

        #[unsafe(method_id(tableView:objectValueForTableColumn:row:))]
        fn value(
            &self,
            _table: &NSTableView,
            column: Option<&NSTableColumn>,
            row: NSInteger,
        ) -> Option<Retained<AnyObject>> {
            let text = (|| {
                let col = column?.identifier().to_string().parse::<usize>().ok()?;
                let row = usize::try_from(row).ok()?;
                self.ivars().borrow().cell.as_ref().map(|f| f(row, col))
            })();
            text.map(|t| Retained::into_super(Retained::into_super(NSString::from_str(&t))))
        }
    }

    // SAFETY: no requirements; the table edits no text.
    unsafe impl NSControlTextEditingDelegate for Table {}

    // SAFETY: the signatures match the protocol.
    unsafe impl NSTableViewDelegate for Table {
        #[unsafe(method(tableViewSelectionDidChange:))]
        fn selection_changed(&self, _note: &NSNotification) {
            if let Some(f) = self.ivars().borrow().selected.as_ref() {
                f();
            }
        }

        #[unsafe(method_id(tableView:toolTipForCell:rect:tableColumn:row:mouseLocation:))]
        fn tool_tip(
            &self,
            _table: &NSTableView,
            _cell: &AnyObject,
            _rect: *mut NSRect,
            column: Option<&NSTableColumn>,
            row: NSInteger,
            _at: objc2_foundation::NSPoint,
        ) -> Option<Retained<NSString>> {
            let text = (|| {
                let col = column?.identifier().to_string().parse::<usize>().ok()?;
                let row = usize::try_from(row).ok()?;
                self.ivars().borrow().tip.as_ref().and_then(|f| f(row, col))
            })();
            text.map(|t| NSString::from_str(&t))
        }

        #[unsafe(method(tableView:willDisplayCell:forTableColumn:row:))]
        fn will_display(
            &self,
            _table: &NSTableView,
            cell: &AnyObject,
            _column: Option<&NSTableColumn>,
            row: NSInteger,
        ) {
            let dim = usize::try_from(row).ok().is_some_and(|r| {
                self.ivars().borrow().dimmed.as_ref().is_some_and(|f| f(r))
            });
            // SAFETY: a cell-based table's cells are NSCells, which answer
            // `setEnabled:`.
            let _: () = unsafe { msg_send![cell, setEnabled: !dim] };
        }
    }
);

impl Table {
    /// An empty table; set its hooks before it shows rows.
    pub fn new() -> Retained<Table> {
        let this = Table::alloc(mtm()).set_ivars(RefCell::new(TableHooks::default()));
        // SAFETY: NSTableView's `initWithFrame:`.
        let t: Retained<Table> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        // SAFETY: the table is its own data source and delegate, which
        // AppKit keeps unretained and which live as long as it does; the
        // double-click selector is implemented above.
        unsafe {
            let _: () = msg_send![&*t, setDataSource: &*t];
            let _: () = msg_send![&*t, setDelegate: &*t];
            let _: () = msg_send![&*t, setTarget: &*t];
            t.setDoubleAction(Some(objc2::sel!(qconvoyDoubleClick:)));
        }
        t
    }

    /// Runs the key hook on `key` as a key press does; true when taken.
    pub fn press(&self, key: KeyPress) -> bool {
        self.ivars().borrow().key.as_ref().is_some_and(|f| f(key))
    }

    /// Sets the hooks.
    pub fn hooks(&self, set: impl FnOnce(&mut TableHooks)) {
        set(&mut self.ivars().borrow_mut());
    }

    /// The table as an `NSTableView`.
    pub fn table(&self) -> &NSTableView {
        self
    }
}
