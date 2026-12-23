//! A text field's placeholder in `secondaryLabelColor`. AppKit draws a
//! `placeholderString` in `placeholderTextColor`, a quarter-opacity label
//! color, which falls under 4.5:1 on the field in Dark; the secondary label
//! color, also dynamic, follows a theme switch at the next draw.

use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSColor, NSFont, NSFontAttributeName, NSForegroundColorAttributeName, NSTextField,
};
use objc2_foundation::{NSAttributedString, NSDictionary, NSString};

/// Shows `text` as `field`'s placeholder in the field's font, or none.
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
    // SAFETY: the keys are AppKit's constants, and the values are the types
    // they take (an NSColor and an NSFont).
    let value = unsafe {
        let attrs: Retained<NSDictionary<_, AnyObject>> = NSDictionary::from_slices(
            &[NSForegroundColorAttributeName, NSFontAttributeName],
            &[color.as_ref(), font.as_ref()],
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
    let value = field.placeholderAttributedString()?;
    if value.length() == 0 {
        return None;
    }
    // SAFETY: the key is AppKit's constant, index 0 is inside the string,
    // and a null range pointer is allowed.
    let color = unsafe {
        value.attribute_atIndex_effectiveRange(
            NSForegroundColorAttributeName,
            0,
            std::ptr::null_mut(),
        )
    }?;
    color.downcast::<NSColor>().ok()
}
