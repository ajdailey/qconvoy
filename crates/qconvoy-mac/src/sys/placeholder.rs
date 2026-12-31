//! The hint color, at least 4.5:1 in every appearance, which AppKit's own
//! `placeholderTextColor` and `secondaryLabelColor` are not, and a text field's
//! placeholder in it. An attributed placeholder takes its line break from its
//! own paragraph style, not the field's, so it carries tail truncation.

use std::ptr::NonNull;

use block2::RcBlock;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSAppearance, NSAppearanceNameAccessibilityHighContrastAqua,
    NSAppearanceNameAccessibilityHighContrastDarkAqua, NSAppearanceNameAqua,
    NSAppearanceNameDarkAqua, NSColor, NSFont, NSFontAttributeName, NSForegroundColorAttributeName,
    NSLineBreakMode, NSMutableParagraphStyle, NSParagraphStyle, NSParagraphStyleAttributeName,
    NSTextField,
};
use objc2_foundation::{NSArray, NSAttributedString, NSDictionary, NSString};

/// The hint color of `appearance`: a gray at 4.5:1 or more on a field, on the
/// window and on a tab page, stronger with Increase Contrast. It is opaque:
/// AppKit can draw a translucent color such as `secondaryLabelColor` more
/// strongly than its alpha, close to entered text (macOS 15 in Dark).
fn color_in(appearance: &NSAppearance) -> Retained<NSColor> {
    // SAFETY: the appearance names are AppKit's constant strings.
    let grays = unsafe {
        [
            (NSAppearanceNameAqua, 0x66),
            (NSAppearanceNameDarkAqua, 0xaa),
            (NSAppearanceNameAccessibilityHighContrastAqua, 0x4d),
            (NSAppearanceNameAccessibilityHighContrastDarkAqua, 0xb4),
        ]
    };
    let names = NSArray::from_slice(&grays.map(|(name, _)| name));
    let best = appearance.bestMatchFromAppearancesWithNames(&names);
    let gray = grays
        .iter()
        .find(|(name, _)| best.as_deref() == Some(*name))
        .map_or(grays[0].1, |(_, gray)| *gray);
    let v = f64::from(gray) / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(v, v, v, 1.0)
}

/// The color of a placeholder and of a hint label. AppKit resolves it at each
/// draw, so it follows a theme switch.
pub fn hint_color() -> Retained<NSColor> {
    let provider = RcBlock::new(|appearance: NonNull<NSAppearance>| -> NonNull<NSColor> {
        // SAFETY: AppKit passes an appearance that is valid for the call.
        let color = color_in(unsafe { appearance.as_ref() });
        let color = Retained::autorelease_ptr(color);
        // SAFETY: a `Retained` is never null, and the pointer stays valid
        // until the caller's autorelease pool drains.
        unsafe { NonNull::new_unchecked(color) }
    });
    // SAFETY: the block returns a valid color.
    unsafe { NSColor::colorWithName_dynamicProvider(None, &provider) }
}

/// Shows `text` as `field`'s placeholder in the field's font, cut at the end
/// with an ellipsis where it does not fit, or none.
pub fn set(field: &NSTextField, text: Option<&str>) {
    let Some(text) = text else {
        field.setPlaceholderAttributedString(None);
        field.setPlaceholderString(None);
        return;
    };
    let color = hint_color();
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
