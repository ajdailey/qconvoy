//! Every Objective-C class the crate defines and every `unsafe` AppKit
//! call, behind safe functions. A class holds its Rust callbacks in its
//! ivars; AppKit keeps targets, delegates and data sources unretained, so
//! the caller keeps the returned object alive as long as the control.

#![allow(unsafe_code)]

mod ax;
#[cfg(feature = "test-input")]
mod contrast;
mod delegates;
mod drop;
#[cfg(feature = "test-input")]
mod exceptions;
mod icon_cell;
pub mod ink;
pub mod placeholder;
#[cfg(feature = "test-input")]
mod pointer;
mod runloop;
mod table;
mod views;

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityAnnouncementKey,
    NSAccessibilityAnnouncementRequestedNotification, NSAccessibilityPostNotificationWithUserInfo,
    NSAccessibilityPriorityKey, NSAccessibilityPriorityLevel, NSAppearance,
    NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication,
    NSControl, NSEvent, NSMenu, NSMenuItem, NSTextField, NSView, NSWindow,
};
use objc2_foundation::{NSArray, NSBundle, NSDictionary, NSNumber, NSString};

pub use ax::AxCell;
#[cfg(feature = "test-input")]
pub use contrast::{increase_contrast, set_increase_contrast};
pub use delegates::{AppDelegate, FieldDelegate, Target, TextDelegate, WindowDelegate};
pub use drop::{DropField, files};
#[cfg(feature = "test-input")]
pub use exceptions::print_exceptions;
pub use icon_cell::icon_button;
#[cfg(feature = "test-input")]
pub use pointer::{hover, park};
#[cfg(feature = "test-input")]
pub use runloop::wait_in_own_mode;
pub use runloop::{WakeObserver, main_loop_waiting};
pub use table::{Dropped, KeyPress, Table, TableHooks, indexes};
pub use views::{Flipped, Panel};

/// A class's optional callback.
type Hook = RefCell<Option<Box<dyn Fn()>>>;

fn call(hook: &Hook) {
    if let Some(f) = hook.borrow().as_ref() {
        f();
    }
}

/// The main thread marker.
#[allow(
    clippy::expect_used,
    reason = "views are built on the main thread and AppKit calls back there only"
)]
pub fn mtm() -> MainThreadMarker {
    MainThreadMarker::new().expect("AppKit runs on the main thread")
}

/// The shared application.
pub fn app() -> Retained<NSApplication> {
    NSApplication::sharedApplication(mtm())
}

/// Activates the application.
pub fn activate() {
    // `activate` needs macOS 14; the targets start at 10.12 and 11.
    #[allow(deprecated)]
    app().activateIgnoringOtherApps(true);
}

/// Activates the Dock. From the Dock, the system lets an application a
/// terminal started activate, which it refuses while the terminal is
/// active (macOS 14 and later).
pub fn activate_dock() {
    let dock = objc2_app_kit::NSRunningApplication::runningApplicationsWithBundleIdentifier(
        &NSString::from_str("com.apple.dock"),
    );
    if let Some(d) = dock.firstObject() {
        d.activateWithOptions(objc2_app_kit::NSApplicationActivationOptions::empty());
    }
}

/// Sends `act:` with the control's tag to `target` on click.
pub fn bind(control: &NSControl, target: &Target, tag: isize) {
    control.setTag(tag);
    // SAFETY: `Target` implements `act:`; the caller keeps `target` alive
    // as long as the control.
    unsafe {
        control.setTarget(Some(target));
        control.setAction(Some(sel!(act:)));
    }
}

/// Sends `act:` with the item's tag to `target` when chosen.
pub fn bind_item(item: &NSMenuItem, target: &Target, tag: isize) {
    item.setTag(tag);
    // SAFETY: as `bind`.
    unsafe {
        item.setTarget(Some(target));
        item.setAction(Some(sel!(act:)));
    }
}

/// A menu item sending `action` to the first responder, as AppKit's
/// standard Edit items do.
pub fn responder_item(title: &str, action: &str, key: &str) -> Retained<NSMenuItem> {
    let sel = Sel::register(&std::ffi::CString::new(action).unwrap_or_default());
    // SAFETY: a nil target sends the standard selector up the responder
    // chain, which ignores it where nothing implements it.
    unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm()),
            &NSString::from_str(title),
            Some(sel),
            &NSString::from_str(key),
        )
    }
}

/// Sets `field`'s delegate.
pub fn set_field_delegate(field: &NSTextField, delegate: &FieldDelegate) {
    // SAFETY: the caller keeps the delegate alive as long as the field.
    unsafe { field.setDelegate(Some(ProtocolObject::from_ref(delegate))) };
}

/// Sets `window`'s delegate.
pub fn set_window_delegate(window: &NSWindow, delegate: &WindowDelegate) {
    window.setDelegate(Some(ProtocolObject::from_ref(delegate)));
}

/// Sets the application delegate.
pub fn set_app_delegate(delegate: &AppDelegate) {
    NSApplication::sharedApplication(mtm()).setDelegate(Some(ProtocolObject::from_ref(delegate)));
}

/// Makes the window `NSWindow::init` returns stay alive after `close`,
/// since the crate owns it through `Retained`.
pub fn keep_on_close(window: &NSWindow) {
    // SAFETY: the window is held by a `Retained` until the crate drops it.
    unsafe { window.setReleasedWhenClosed(false) };
}

/// Sets the window's full-screen role before its first display: `primary`
/// takes full screen and tiles; otherwise it joins another window's full
/// screen and never tiles. Left unset, AppKit recomputes the role during
/// display, and a change inserts the full-screen button into the title bar
/// while AppKit enumerates its subviews, which raises `NSGenericException`
/// and ends the process.
fn full_screen_role(window: &NSWindow, primary: bool) {
    use objc2_app_kit::NSWindowCollectionBehavior as B;
    let role = if primary {
        B::FullScreenPrimary | B::FullScreenAllowsTiling
    } else {
        B::FullScreenAuxiliary | B::FullScreenDisallowsTiling
    };
    window.setCollectionBehavior(window.collectionBehavior() | role);
}

/// The named appearance, Light or Dark; `None` follows the system.
pub fn appearance(dark: Option<bool>) -> Option<Retained<NSAppearance>> {
    // SAFETY: the appearance names are AppKit's constant strings.
    let name = match dark? {
        true => unsafe { NSAppearanceNameDarkAqua },
        false => unsafe { NSAppearanceNameAqua },
    };
    NSAppearance::appearanceNamed(name)
}

/// True when `view` draws with a dark appearance.
pub fn is_dark(view: &NSView) -> bool {
    dark_appearance(&view.effectiveAppearance())
}

/// True when the application draws with a dark appearance. It follows
/// `setAppearance:` at once, where a view's appearance follows only at its
/// next display.
pub fn app_is_dark() -> bool {
    dark_appearance(&app().effectiveAppearance())
}

fn dark_appearance(appearance: &NSAppearance) -> bool {
    // SAFETY: the appearance names are AppKit's constant strings.
    let names = unsafe { NSArray::from_slice(&[NSAppearanceNameAqua, NSAppearanceNameDarkAqua]) };
    appearance
        .bestMatchFromAppearancesWithNames(&names)
        // SAFETY: as above.
        .is_some_and(|n| &*n == unsafe { NSAppearanceNameDarkAqua })
}

/// Asks VoiceOver to speak `text`, politely, from `element`.
pub fn announce(element: &NSView, text: &str) {
    let text = NSString::from_str(text);
    let priority = NSNumber::new_isize(NSAccessibilityPriorityLevel::Medium.0);
    // SAFETY: the keys and the notification are AppKit's constants, and the
    // values are the types the announcement API takes (a string and a
    // priority number).
    unsafe {
        let info: Retained<NSDictionary<_, AnyObject>> = NSDictionary::from_slices(
            &[NSAccessibilityAnnouncementKey, NSAccessibilityPriorityKey],
            &[text.as_ref(), priority.as_ref()],
        );
        NSAccessibilityPostNotificationWithUserInfo(
            element,
            NSAccessibilityAnnouncementRequestedNotification,
            Some(&info),
        );
    }
}

/// Shows `menu` with its top left at `at` in `view`'s coordinates.
pub fn popup(menu: &NSMenu, at: objc2_foundation::NSPoint, view: &NSView) {
    menu.popUpMenuPositioningItem_atLocation_inView(None, at, Some(view));
}

/// The first responder's view, when it is a view.
pub fn first_responder(window: &NSWindow) -> Option<Retained<NSView>> {
    window.firstResponder()?.downcast::<NSView>().ok()
}

/// The control holding `window`'s focus: the first responder, or the text
/// field whose editor it is. A field's editor comes and goes as editing
/// starts and ends; the field stays.
pub fn focus_owner(window: &NSWindow) -> Option<Retained<NSView>> {
    let first = first_responder(window)?;
    let editing = first
        .downcast_ref::<objc2_app_kit::NSTextView>()
        .is_some_and(|t| t.isFieldEditor());
    if !editing {
        return Some(first);
    }
    let mut at = Some(first.clone());
    while let Some(v) = at {
        if v.downcast_ref::<NSTextField>().is_some() {
            return Some(v);
        }
        // SAFETY: `superview` returns the parent or nil.
        at = unsafe { v.superview() };
    }
    Some(first)
}

/// Selects every row of `table`.
pub fn select_all(table: &Table) {
    // SAFETY: `selectAll:` takes any sender.
    unsafe { table.selectAll(None) };
}

/// The characters of a key event without modifiers, as one code point.
pub fn key_char(event: &NSEvent) -> Option<char> {
    event
        .charactersIgnoringModifiers()?
        .to_string()
        .chars()
        .next()
}

/// Ends the application's run loop at once: `stop:` takes effect after the
/// next event, so an empty event is posted.
pub fn stop_app() {
    let app = NSApplication::sharedApplication(mtm());
    app.stop(None);
    let event = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
        objc2_app_kit::NSEventType::ApplicationDefined,
        objc2_foundation::NSPoint::new(0.0, 0.0),
        objc2_app_kit::NSEventModifierFlags::empty(),
        0.0,
        0,
        None,
        0,
        0,
        0,
    );
    if let Some(e) = event {
        app.postEvent_atStart(&e, true);
    }
}

thread_local! {
    static KEEP: RefCell<Vec<Retained<AnyObject>>> = const { RefCell::new(Vec::new()) };
}

/// Keeps `object` alive until the process ends: the delegates of the main
/// windows' text fields and Send's text view, which AppKit holds unretained.
pub fn keep(object: Retained<AnyObject>) {
    KEEP.with(|k| k.borrow_mut().push(object));
}

/// Sends `cancelOperation:` to `window`, as Escape does when no control
/// takes it.
pub fn cancel_operation(window: &NSWindow) {
    // SAFETY: NSResponder declares `- (void)cancelOperation:(id)sender`.
    let _: () = unsafe { msg_send![window, cancelOperation: Option::<&AnyObject>::None] };
}

/// Puts `text` on the general pasteboard.
pub fn copy_text(text: &str) {
    let board = objc2_app_kit::NSPasteboard::generalPasteboard();
    board.clearContents();
    // SAFETY: AppKit's constant type name for plain text.
    let kind = unsafe { objc2_app_kit::NSPasteboardTypeString };
    board.setString_forType(&NSString::from_str(text), kind);
}

/// The general pasteboard's plain text.
pub fn pasted_text() -> Option<String> {
    let board = objc2_app_kit::NSPasteboard::generalPasteboard();
    // SAFETY: as `copy_text`.
    let kind = unsafe { objc2_app_kit::NSPasteboardTypeString };
    board.stringForType(kind).map(|s| s.to_string())
}

/// Shows `on` or `off` in place of the check mark of a check or radio item.
pub fn state_images(
    item: &NSMenuItem,
    on: Option<&objc2_app_kit::NSImage>,
    off: Option<&objc2_app_kit::NSImage>,
) {
    // SAFETY: both images are non-nil whenever the icons draw; a nil
    // on-state image falls back to the check mark.
    if let Some(on) = on {
        unsafe { item.setOnStateImage(Some(on)) };
    }
    item.setOffStateImage(off);
}

/// Labels `view` for VoiceOver with the text of `label`.
pub fn title_element(view: &NSView, label: &NSView) {
    // SAFETY: the title element is a view of the same window, alive as
    // long as the field.
    unsafe { view.setAccessibilityTitleUIElement(Some(label)) };
}

/// Sets the context menu of `view`.
pub fn set_menu(view: &NSView, menu: &NSMenu) {
    // SAFETY: the menu is retained by the view.
    unsafe { view.setMenu(Some(menu)) };
}

/// Starts or stops the spinning of `spinner`.
pub fn spin(spinner: &objc2_app_kit::NSProgressIndicator, on: bool) {
    // SAFETY: `startAnimation:` and `stopAnimation:` take any sender.
    unsafe {
        if on {
            spinner.startAnimation(None);
        } else {
            spinner.stopAnimation(None);
        }
    }
}

/// True when the program runs from an application bundle that has an icon.
pub fn bundle_has_icon() -> bool {
    NSBundle::mainBundle()
        .objectForInfoDictionaryKey(&NSString::from_str("CFBundleIconFile"))
        .is_some()
}

/// Sets the Dock icon.
pub fn set_app_icon(image: &objc2_app_kit::NSImage) {
    // SAFETY: AppKit copies the image.
    unsafe { app().setApplicationIconImage(Some(image)) };
}

/// Runs the main run loop in its default mode for up to `wait`, handing
/// each event to the application inside an autorelease pool, as
/// `NSApplication::run` does; the display tests' pump. Without the pool,
/// every object AppKit autoreleases stays alive, closed windows included.
pub fn pump_once(wait: std::time::Duration) {
    let app = app();
    let until = objc2_foundation::NSDate::dateWithTimeIntervalSinceNow(wait.as_secs_f64());
    // SAFETY: AppKit's constant run-loop mode name.
    let mode = unsafe { objc2_foundation::NSDefaultRunLoopMode };
    loop {
        let more = objc2::rc::autoreleasepool(|_| {
            let e = app.nextEventMatchingMask_untilDate_inMode_dequeue(
                objc2_app_kit::NSEventMask::Any,
                Some(&until),
                mode,
                true,
            );
            e.inspect(|e| app.sendEvent(e)).is_some()
        });
        if !more {
            break;
        }
    }
}

/// Types `text` into `field` through its editor, as a keyboard does, so
/// its delegate sees the edit; the display tests' input.
pub fn type_text(window: &NSWindow, field: &NSView, text: &str) -> bool {
    if !window.makeFirstResponder(Some(field)) {
        return false;
    }
    let Some(editor) = window
        .firstResponder()
        .and_then(|r| r.downcast::<objc2_app_kit::NSTextView>().ok())
    else {
        return false;
    };
    use objc2_app_kit::NSTextInputClient;
    let not_found = objc2_foundation::NSRange::new(objc2_foundation::NSNotFound as usize, 0);
    // SAFETY: an NSString is what `insertText:replacementRange:` takes;
    // NSNotFound replaces the selection.
    unsafe { editor.insertText_replacementRange(&NSString::from_str(text), not_found) };
    true
}

/// Runs the key-binding command `command` (`insertNewline:`) in `window`'s
/// first responder as a key press does, so a field's delegate sees it.
pub fn do_command(window: &NSWindow, command: &str) {
    let sel = Sel::register(&std::ffi::CString::new(command).unwrap_or_default());
    use objc2_app_kit::NSStandardKeyBindingResponding;
    if let Some(r) = window.firstResponder() {
        // SAFETY: the selector is a registered command selector, which a
        // responder ignores when it does not implement it.
        unsafe { r.doCommandBySelector(sel) };
    }
}

/// True while AppKit shows a tooltip window of the application.
pub fn tooltip_shown() -> bool {
    app().windows().iter().any(|w| {
        w.isVisible()
            && w.class()
                .name()
                .to_str()
                .is_ok_and(|n| n.contains("ToolTip"))
    })
}

/// Sends `control`'s action to its target, as a click does.
pub fn fire(control: &NSControl) {
    let target = control.target();
    // SAFETY: the control's own action and target.
    unsafe { control.sendAction_to(control.action(), target.as_deref()) };
}

/// `view` drawn into a PNG at the screen's scale, title bar left out.
pub fn snapshot(view: &NSView) -> Option<Vec<u8>> {
    let bounds = view.bounds();
    let rep = view.bitmapImageRepForCachingDisplayInRect(bounds)?;
    view.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
    let props = NSDictionary::new();
    // SAFETY: an empty property dictionary is valid for PNG.
    let data = unsafe {
        rep.representationUsingType_properties(objc2_app_kit::NSBitmapImageFileType::PNG, &props)
    }?;
    Some(data.to_vec())
}

/// The sRGB color at the center of `image`, as `0xRRGGBB`.
pub fn center_rgb(image: &objc2_app_kit::NSImage) -> Option<u32> {
    let data = image.TIFFRepresentation()?;
    let rep = objc2_app_kit::NSBitmapImageRep::imageRepWithData(&data)?;
    let (w, h) = (rep.pixelsWide(), rep.pixelsHigh());
    let c = rep
        .colorAtX_y(w / 2, h / 2)?
        .colorUsingColorSpace(&objc2_app_kit::NSColorSpace::sRGBColorSpace())?;
    let ch = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    Some((ch(c.redComponent()) << 16) | (ch(c.greenComponent()) << 8) | ch(c.blueComponent()))
}

/// Shows `column`'s title in its header in `font`, as its attributed title:
/// after `setFont:` alone the header cell's font still reads AppKit's 11 pt
/// (measured on the macOS 15 runners).
pub fn set_header_font(column: &objc2_app_kit::NSTableColumn, font: &objc2_app_kit::NSFont) {
    let cell = column.headerCell();
    cell.setFont(Some(font));
    // SAFETY: NSFontAttributeName is AppKit's constant key, and its value
    // is an NSFont, the type the key takes.
    let title = unsafe {
        let attrs: Retained<NSDictionary<_, AnyObject>> =
            NSDictionary::from_slices(&[objc2_app_kit::NSFontAttributeName], &[font.as_ref()]);
        objc2_foundation::NSAttributedString::initWithString_attributes(
            <objc2_foundation::NSAttributedString as objc2::AnyThread>::alloc(),
            &column.title(),
            Some(&attrs),
        )
    };
    cell.setAttributedStringValue(&title);
}

/// Sets the font of `column`'s cells.
pub fn set_cell_font(column: &objc2_app_kit::NSTableColumn, font: &objc2_app_kit::NSFont) {
    let cell = column.dataCell();
    // SAFETY: a cell-based column's data cell is an NSCell, which answers
    // `setFont:`.
    let _: () = unsafe { msg_send![&*cell, setFont: font] };
}

/// A titled, closable, resizable window of `width` by `height` points.
pub fn main_window(width: f64, height: f64) -> Retained<NSWindow> {
    use objc2_app_kit::{NSBackingStoreType, NSWindowStyleMask};
    let style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::Miniaturizable
        | NSWindowStyleMask::Resizable;
    let rect = objc2_foundation::NSRect::new(
        objc2_foundation::NSPoint::new(0.0, 0.0),
        objc2_foundation::NSSize::new(width, height),
    );
    // SAFETY: the designated initializer; `keep_on_close` stops AppKit
    // releasing the window the crate holds.
    let w = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm()),
            rect,
            style,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    keep_on_close(&w);
    full_screen_role(&w, true);
    w
}

/// Sends the standard action `action` (`copy:`) up the responder chain of
/// `window`'s first responder, whether or not the window is key; false
/// when nothing in the chain takes it.
pub fn send_action(window: &NSWindow, action: &str) -> bool {
    let sel = Sel::register(&std::ffi::CString::new(action).unwrap_or_default());
    let Some(first) = window.firstResponder() else {
        return false;
    };
    // SAFETY: every caller passes an action selector,
    // `- (void)name:(id)sender`, which a responder takes or passes on.
    unsafe { first.tryToPerform_with(sel, None) }
}

/// The macOS version, `15.1` or `15.1.2`.
pub fn os_version() -> String {
    let v = objc2_foundation::NSProcessInfo::processInfo().operatingSystemVersion();
    match v.patchVersion {
        0 => format!("{}.{}", v.majorVersion, v.minorVersion),
        p => format!("{}.{}.{p}", v.majorVersion, v.minorVersion),
    }
}
