//! A text field's placeholder in `secondaryLabelColor`. AppKit draws a
//! `placeholderString` in `placeholderTextColor`, a quarter-opacity label
//! color, which falls under 4.5:1 on the field in Dark; the secondary label
//! color, also dynamic, follows a theme switch at the next draw. An
//! attributed placeholder takes its line break from its own paragraph style,
//! not the field's, so it carries tail truncation.

use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSColor, NSFont, NSFontAttributeName, NSForegroundColorAttributeName, NSLineBreakMode,
    NSMutableParagraphStyle, NSParagraphStyle, NSParagraphStyleAttributeName, NSTextField,
};
use objc2_foundation::{NSAttributedString, NSDictionary, NSString};

/// Shows `text` as `field`'s placeholder in the field's font, cut at the end
/// with an ellipsis where it does not fit, or none.
pub fn set(field: &NSTextField, text: Option<&str>) {
    let Some(text) = text else {
        field.setPlaceholderAttributedString(None);
        field.setPlaceholderString(None);
        return;
    };
    let color = NSColor::secondaryLabelColor();
    let font = field
        .font()
        .unwrap_or_else(|| NSFont::systemFontOfSize(0.0));
    let style = NSMutableParagraphStyle::new();
    style.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    // SAFETY: the keys are AppKit's constants, and the values are the types
    // they take (an NSColor, an NSFont and an NSParagraphStyle).
    let value = unsafe {
        let attrs: Retained<NSDictionary<_, AnyObject>> = NSDictionary::from_slices(
            &[
                NSForegroundColorAttributeName,
                NSFontAttributeName,
                NSParagraphStyleAttributeName,
            ],
            &[color.as_ref(), font.as_ref(), style.as_ref()],
        );
        NSAttributedString::initWithString_attributes(
            NSAttributedString::alloc(),
            &NSString::from_str(text),
            Some(&attrs),
        )
    };
    field.setPlaceholderAttributedString(Some(&value));
}

/// `field`'s placeholder text; `None` without one.
pub fn text(field: &NSTextField) -> Option<String> {
    field
        .placeholderAttributedString()
        .map(|a| a.string().to_string())
        .filter(|s| !s.is_empty())
}

/// Sets `field`'s placeholder again in its font, after a zoom.
pub fn refresh(field: &NSTextField) {
    if let Some(t) = text(field) {
        set(field, Some(&t));
    }
}

/// The color `field` draws its placeholder in; `None` without a placeholder
/// or a color attribute.
pub fn color(field: &NSTextField) -> Option<Retained<NSColor>> {
    // SAFETY: the key is AppKit's constant.
    attribute(field, unsafe { NSForegroundColorAttributeName })?
        .downcast::<NSColor>()
        .ok()
}

/// How `field` breaks a placeholder that does not fit; `None` without a
/// placeholder or a paragraph style.
pub fn line_break(field: &NSTextField) -> Option<NSLineBreakMode> {
    // SAFETY: the key is AppKit's constant.
    let style = attribute(field, unsafe { NSParagraphStyleAttributeName })?;
    Some(style.downcast::<NSParagraphStyle>().ok()?.lineBreakMode())
}

/// The `key` attribute of `field`'s placeholder at its first character.
fn attribute(
    field: &NSTextField,
    key: &objc2_foundation::NSAttributedStringKey,
) -> Option<Retained<AnyObject>> {
    let value = field.placeholderAttributedString()?;
    if value.length() == 0 {
        return None;
    }
    // SAFETY: index 0 is inside the string, and a null range pointer is
    // allowed.
    unsafe { value.attribute_atIndex_effectiveRange(key, 0, std::ptr::null_mut()) }
}
