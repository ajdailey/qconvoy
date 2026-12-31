//! Text colors that AppKit resolves at each draw, so they follow a theme
//! switch, at least 4.5:1 in every appearance. AppKit's own
//! `placeholderTextColor`, `secondaryLabelColor`, `systemRedColor` and
//! `linkColor` read less in some.

use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAppearance, NSAppearanceNameAccessibilityHighContrastAqua,
    NSAppearanceNameAccessibilityHighContrastDarkAqua, NSAppearanceNameAqua,
    NSAppearanceNameDarkAqua, NSColor,
};
use objc2_foundation::NSArray;
use qconvoy_app::ink::Ink;

/// One `0xRRGGBB` for each of Light, Dark, and the two with Increase Contrast.
type Shades = [u32; 4];

/// The one of `shades` for `appearance`. It is opaque: AppKit can draw a
/// translucent color such as `secondaryLabelColor` more strongly than its
/// alpha, close to entered text (macOS 15 in Dark).
fn color_in(appearance: &NSAppearance, shades: Shades) -> Retained<NSColor> {
    // SAFETY: the appearance names are AppKit's constant strings.
    let names = unsafe {
        [
            NSAppearanceNameAqua,
            NSAppearanceNameDarkAqua,
            NSAppearanceNameAccessibilityHighContrastAqua,
            NSAppearanceNameAccessibilityHighContrastDarkAqua,
        ]
    };
    let best = appearance.bestMatchFromAppearancesWithNames(&NSArray::from_slice(&names));
    let rgb = names
        .iter()
        .zip(shades)
        .find(|(name, _)| best.as_deref() == Some(**name))
        .map_or(shades[0], |(_, rgb)| rgb);
    let part = |shift: u32| f64::from((rgb >> shift) & 0xff) / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(part(16), part(8), part(0), 1.0)
}

/// A color that draws as the one of `shades` for the appearance.
fn dynamic(shades: Shades) -> Retained<NSColor> {
    let provider = RcBlock::new(
        move |appearance: NonNull<NSAppearance>| -> NonNull<NSColor> {
            // SAFETY: AppKit passes an appearance that is valid for the call.
            let color = color_in(unsafe { appearance.as_ref() }, shades);
            let color = Retained::autorelease_ptr(color);
            // SAFETY: a `Retained` is never null, and the pointer stays valid
            // until the caller's autorelease pool drains.
            unsafe { NonNull::new_unchecked(color) }
        },
    );
    // SAFETY: the block returns a valid color.
    unsafe { NSColor::colorWithName_dynamicProvider(None, &provider) }
}

/// The color of a placeholder and of a hint label: a gray at 4.5:1 or more on
/// a field, on the window and on a tab page.
pub fn hint_color() -> Retained<NSColor> {
    dynamic([0x66_6666, 0xaa_aaaa, 0x4d_4d4d, 0xb4_b4b4])
}

/// The color of `ink`.
pub fn color(ink: Ink) -> Retained<NSColor> {
    dynamic([
        ink.rgb(false, false),
        ink.rgb(true, false),
        ink.rgb(false, true),
        ink.rgb(true, true),
    ])
}
