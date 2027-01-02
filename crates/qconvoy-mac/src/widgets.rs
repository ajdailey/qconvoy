//! Control builders and helpers every window uses: the zoomed fonts and
//! spacing, accessible names from `labels`, enabled-state rendering and
//! frame placement in a flipped parent.

use std::cell::{Cell, RefCell};

use objc2::rc::{Retained, Weak};
use objc2::{MainThreadOnly, Message};
use objc2_app_kit::{
    NSAccessibility, NSAutoresizingMaskOptions, NSBezelStyle, NSButton, NSButtonType,
    NSCellImagePosition, NSControl, NSFont, NSLineBreakMode, NSPopUpButton, NSTextField,
    NSUserInterfaceItemIdentification, NSView, NSWindow,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use qconvoy_app::catalog;
use qconvoy_app::enablement::Enabled;
use qconvoy_app::keymap::{KeyForm, Program, display};
use qconvoy_app::labels::{self, Control};
use qconvoy_app::parts;

use crate::icons::{self, Icon};
use crate::sys::mtm;

/// The spacing unit at 100 % zoom (`layout.md` "Layout rules"), points.
pub const UNIT: f64 = 8.0;
/// The body font size at 100 % zoom, points: AppKit's system size.
pub const BODY: f64 = 13.0;
/// The least height of a table's rows area: about four rows.
pub const TABLE_MIN: f64 = 96.0;

/// A control's font.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weight {
    /// The body font.
    Body,
    /// Bold body.
    Bold,
    /// The smaller font of About's runtime facts.
    Small,
    /// About's title: bold, 3 pt over the body.
    Title,
}

/// A button icon's side at 100 % zoom, points.
pub const ICON: f64 = 16.0;

thread_local! {
    static ZOOM: Cell<u16> = const { Cell::new(100) };
    static ZOOMED: RefCell<Vec<(Weak<NSControl>, Weight)>> = const { RefCell::new(Vec::new()) };
    static ICONS: RefCell<Vec<(Weak<NSButton>, Icon)>> = const { RefCell::new(Vec::new()) };
}

/// The zoom in percent.
pub fn zoom() -> u16 {
    ZOOM.with(Cell::get)
}

/// `points` at the zoom.
pub fn scaled(points: f64) -> f64 {
    points * f64::from(zoom()) / 100.0
}

/// The spacing unit at the zoom.
pub fn unit() -> f64 {
    scaled(UNIT)
}

/// The font of `weight` at the zoom.
pub fn font(weight: Weight) -> Retained<NSFont> {
    match weight {
        Weight::Body => NSFont::systemFontOfSize(scaled(BODY)),
        Weight::Bold => NSFont::boldSystemFontOfSize(scaled(BODY)),
        Weight::Small => NSFont::systemFontOfSize(scaled(BODY - 2.0)),
        Weight::Title => NSFont::boldSystemFontOfSize(scaled(BODY + 3.0)),
    }
}

/// Sets `control`'s font for `weight` and refreshes it at each zoom while
/// the control lives.
pub fn zoomed(control: &NSControl, weight: Weight) {
    control.setFont(Some(&font(weight)));
    ZOOMED.with(|z| z.borrow_mut().push((Weak::new(control), weight)));
}

/// Shows `icon` on `button` at the zoom, and again at each zoom while the
/// button lives.
fn zoomed_icon(button: &NSButton, icon: Icon) {
    button.setImage(icons::ui_at(icon, scaled(ICON)).as_deref());
    ICONS.with(|i| i.borrow_mut().push((Weak::new(button), icon)));
}

/// The live entries of `list`; freed controls leave it.
fn live<T: Message, V: Copy>(list: &mut Vec<(Weak<T>, V)>) -> Vec<(Retained<T>, V)> {
    let mut out = Vec::new();
    list.retain(|(weak, v)| match weak.load() {
        Some(c) => {
            out.push((c, *v));
            true
        }
        None => false,
    });
    out
}

/// Sets the zoom and every live zoomed control's font and button icon,
/// attached or not, so a control out of its view at a zoom still matches
/// it when shown again.
pub fn set_zoom(percent: u16) {
    ZOOM.with(|z| z.set(percent));
    let controls = ZOOMED.with(|z| live(&mut z.borrow_mut()));
    for (c, w) in &controls {
        c.setFont(Some(&font(*w)));
        if let Some(field) = c.downcast_ref::<NSTextField>() {
            crate::sys::placeholder::refresh(field);
        }
    }
    parts::mark("zoom-fonts");
    let buttons = ICONS.with(|i| live(&mut i.borrow_mut()));
    for (b, icon) in &buttons {
        b.setImage(icons::ui_at(*icon, scaled(ICON)).as_deref());
    }
    parts::mark("zoom-icons");
}

/// Drops `window`'s controls from the zoom lists, which hold each control
/// weakly. Call when the window closes for good: a closed window can
/// outlive its owner with its controls attached, and every later zoom would
/// set their fonts.
pub fn forget(window: &NSWindow) {
    ZOOMED.with(|z| {
        z.borrow_mut()
            .retain(|(c, _)| c.load().is_some_and(|c| !inside(&c, window)));
    });
    ICONS.with(|i| {
        i.borrow_mut()
            .retain(|(b, _)| b.load().is_some_and(|b| !inside(&b, window)));
    });
}

/// The live controls in the zoom lists, button icons included.
pub fn zoom_entries() -> usize {
    let controls = ZOOMED.with(|z| {
        z.borrow()
            .iter()
            .filter(|(c, _)| c.load().is_some())
            .count()
    });
    let buttons = ICONS.with(|i| {
        i.borrow()
            .iter()
            .filter(|(b, _)| b.load().is_some())
            .count()
    });
    controls + buttons
}

fn inside(view: &NSView, window: &NSWindow) -> bool {
    view.window().is_some_and(|w| std::ptr::eq(&*w, window))
}

/// The controls in `window` a zoom sets the font of.
pub fn zoomed_controls(window: &NSWindow) -> usize {
    ZOOMED.with(|z| {
        z.borrow()
            .iter()
            .filter(|(c, _)| c.load().is_some_and(|c| inside(&c, window)))
            .count()
    })
}

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

/// A label showing `text` in the body font at the zoom, outside the zoom
/// list: for measuring text only.
pub fn probe(text: &str) -> Retained<NSTextField> {
    let l = NSTextField::labelWithString(&ns(text), mtm());
    l.setFont(Some(&font(Weight::Body)));
    l
}

/// A label showing `text`.
pub fn label(text: &str) -> Retained<NSTextField> {
    label_in(text, Weight::Body)
}

/// A label showing `text` in the font of `weight`.
pub fn label_in(text: &str, weight: Weight) -> Retained<NSTextField> {
    let l = NSTextField::labelWithString(&ns(text), mtm());
    zoomed(&l, weight);
    l
}

/// A one-line label that cuts its text with an ellipsis.
pub fn cut_label(text: &str) -> Retained<NSTextField> {
    let l = label(text);
    l.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    l.setUsesSingleLineMode(true);
    l
}

/// An editable one-line text field.
pub fn field() -> Retained<NSTextField> {
    let f = NSTextField::new(mtm());
    f.setUsesSingleLineMode(true);
    f.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    zoomed(&f, Weight::Body);
    f
}

/// The width a field in `field`'s font needs to show `sample` whole.
pub fn field_width(field: &NSTextField, sample: &str) -> f64 {
    let probe = NSTextField::new(mtm());
    probe.setFont(field.font().as_deref());
    probe.setStringValue(&ns(sample));
    probe.cell().map_or(0.0, |c| c.cellSize().width)
}

/// A read-only field: its text can be selected and copied, and Tab reaches
/// it; Browse, a drop or a command sets it.
pub fn read_only() -> Retained<NSTextField> {
    let f = NSTextField::new(mtm());
    read_only_field(&f);
    f
}

/// Makes `f` a one-line read-only field, as [`read_only`] builds one.
pub fn read_only_field(f: &NSTextField) {
    f.setUsesSingleLineMode(true);
    f.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    zoomed(f, Weight::Body);
    f.setEditable(false);
    f.setSelectable(true);
}

/// A push button with `text` (its `&` dropped) and `icon` before it. Its
/// bezel is the flexible push bezel, which spans the frame the layout gives
/// it: the push bezel keeps AppKit's fixed control height inside a taller
/// frame, so at 150 % zoom the text overflows it.
pub fn button(text: &str, icon: Option<Icon>) -> Retained<NSButton> {
    let b = crate::sys::icon_button();
    b.setButtonType(NSButtonType::MomentaryPushIn);
    b.setBezelStyle(NSBezelStyle::FlexiblePush);
    b.setTitle(&ns(&display(text)));
    if let Some(icon) = icon {
        zoomed_icon(&b, icon);
        b.setImagePosition(NSCellImagePosition::ImageLeading);
        // Keeps the icon beside the text in a button wider than its text.
        b.setImageHugsTitle(true);
    }
    zoomed(&b, Weight::Body);
    b
}

/// A square button showing `icon` only, named `name`.
pub fn icon_button(icon: Icon, name: &str) -> Retained<NSButton> {
    let b = crate::sys::icon_button();
    b.setButtonType(NSButtonType::MomentaryPushIn);
    b.setBezelStyle(NSBezelStyle::FlexiblePush);
    b.setTitle(&ns(""));
    zoomed_icon(&b, icon);
    b.setImagePosition(NSCellImagePosition::ImageOnly);
    b.setAccessibilityLabel(Some(&ns(name)));
    b
}

/// A check box with `text`.
pub fn check(text: &str) -> Retained<NSButton> {
    let b = NSButton::new(mtm());
    b.setButtonType(NSButtonType::Switch);
    b.setTitle(&ns(&display(text)));
    zoomed(&b, Weight::Body);
    b
}

/// A drop-down list. Its bezel is the flexible push bezel, as a text
/// button's, so its text stays centered in a row taller than AppKit's fixed
/// control height.
pub fn popup() -> Retained<NSPopUpButton> {
    let p = NSPopUpButton::new(mtm());
    p.setPullsDown(false);
    p.setBezelStyle(NSBezelStyle::FlexiblePush);
    zoomed(&p, Weight::Body);
    p
}

/// Gives `view` the accessible name and help of `control`.
pub fn describe(view: &NSView, control: Control) {
    let l = labels::label(control);
    view.setAccessibilityLabel(Some(&ns(l.name)));
    view.setAccessibilityHelp(Some(&ns(l.hint)));
}

/// Sets `field`'s text unless it shows it already.
pub fn set_text(field: &NSTextField, text: &str) {
    if field.stringValue().to_string() != text {
        field.setStringValue(&ns(text));
    }
}

/// Sets `view`'s tooltip.
pub fn tip(view: &NSView, text: &str) {
    view.setToolTip(Some(&ns(text)));
}

/// Renders `control`'s enabled state on `view`: enabled or not, the
/// tooltip of `labels::tooltip` in the macOS key form (the disabled reason,
/// or the hint with keys) and the accessible help (the reason or the hint).
pub fn render(view: &NSControl, program: Program, control: Control, enabled: Enabled) {
    view.setEnabled(enabled.is_ok());
    let text = labels::tooltip(program, control, KeyForm::Mac, enabled);
    if view.toolTip().map(|t| t.to_string()).as_deref() != Some(text.as_str()) {
        view.setToolTip(Some(&ns(&text)));
        let help = match enabled {
            Ok(()) => labels::label(control).hint,
            Err(reason) => catalog::reason(reason),
        };
        view.setAccessibilityHelp(Some(&ns(help)));
    }
    cover(view, enabled.is_err().then_some(text.as_str()));
}

/// The identifier of a disabled control's tooltip cover.
const COVER: &str = "qconvoy.disabled-tip";

/// Shows `tip` over `control` through a plain subview covering it, or hides
/// that cover for `None`. AppKit shows no tooltip over a disabled control;
/// the cover is not a control, so it shows the reason.
fn cover(control: &NSControl, tip: Option<&str>) {
    let id = ns(COVER);
    let found = control
        .subviews()
        .iter()
        .find(|v| v.identifier().is_some_and(|i| *i == *id));
    match (found, tip) {
        (Some(c), Some(t)) => {
            if c.toolTip().map(|s| s.to_string()).as_deref() != Some(t) {
                c.setToolTip(Some(&ns(t)));
            }
            c.setHidden(false);
        }
        (Some(c), None) => c.setHidden(true),
        (None, Some(t)) => {
            let c = NSView::initWithFrame(NSView::alloc(mtm()), control.bounds());
            c.setAutoresizingMask(
                NSAutoresizingMaskOptions::ViewWidthSizable
                    | NSAutoresizingMaskOptions::ViewHeightSizable,
            );
            c.setIdentifier(Some(&id));
            c.setToolTip(Some(&ns(t)));
            c.setAccessibilityElement(false);
            control.addSubview(&c);
        }
        (None, None) => {}
    }
}

/// The size `view` asks for, as its alignment rectangle: the part AppKit
/// draws, without a push button's shadow margin.
pub fn fit(view: &NSView) -> NSSize {
    let f = view.fittingSize();
    view.alignmentRectForFrame(NSRect::new(NSPoint::new(0.0, 0.0), f))
        .size
}

/// Places `view`'s alignment rectangle at `x`, `y` (top left, in a flipped
/// parent), `w` by `h`.
pub fn place(view: &NSView, x: f64, y: f64, w: f64, h: f64) {
    let r = NSRect::new(
        NSPoint::new(x.round(), y.round()),
        NSSize::new(w.max(0.0).round(), h.max(0.0).round()),
    );
    let frame = view.frameForAlignmentRect(r);
    if view.frame() != frame {
        view.setFrame(frame);
    }
}

/// `view`'s alignment rectangle as x, y, width, height.
pub fn frame(view: &NSView) -> (f64, f64, f64, f64) {
    let f = view.alignmentRectForFrame(view.frame());
    (f.origin.x, f.origin.y, f.size.width, f.size.height)
}
