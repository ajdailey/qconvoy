//! Every placeholder, hint label, error, link and status text of both programs,
//! drawn, reads at 4.5:1 or more on what is behind it across theme switches, and
//! a colored one stays apart from ordinary text. A placeholder wider than its field is cut at the end.

use std::cell::Cell;
use std::collections::HashMap;

use block2::RcBlock;
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAttributedStringNSStringDrawing, NSButton, NSColor,
    NSColorRenderingIntent, NSColorSpace, NSLineBreakMode, NSTextField, NSView, NSWindow,
    NSWorkspace,
};
use objc2_foundation::NSString;
use qconvoy_app::about::PROJECT_URL;
use qconvoy_app::keymap::CommandId;
use qconvoy_mac::sys;

use super::harness::*;
use super::plumbing_cases::find;

/// The least contrast of a text with what is behind it.
const MIN: f64 = 4.5;

/// The least contrast between ordinary text and a colored one. AppKit's own
/// `secondaryLabelColor` reads 1.4:1 with Increase Contrast.
const APART: f64 = 1.5;

/// WCAG relative luminance of sRGB `c`, components 0 to 1.
fn relative_luminance(c: [f64; 3]) -> f64 {
    let channel = |c: f64| {
        if c <= 0.039_28 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(c[0]) + 0.7152 * channel(c[1]) + 0.0722 * channel(c[2])
}

/// `color` in sRGB with its alpha, resolved for `appearance`.
pub fn resolved(appearance: &NSAppearance, color: &NSColor) -> [f64; 4] {
    let out = Cell::new([0.0; 4]);
    let read = RcBlock::new(|| {
        let c = color
            .colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())
            .expect("an sRGB color");
        out.set([
            c.redComponent(),
            c.greenComponent(),
            c.blueComponent(),
            c.alphaComponent(),
        ]);
    });
    appearance.performAsCurrentDrawingAppearance(&read);
    out.get()
}

/// `top` with its alpha over the opaque `under`.
pub fn over(top: [f64; 4], under: [f64; 3]) -> [f64; 3] {
    let a = top[3];
    [0, 1, 2].map(|k| a * top[k] + (1.0 - a) * under[k])
}

/// The WCAG contrast of `a` and `b`.
pub fn ratio(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (a, b) = (relative_luminance(a), relative_luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The pixels of `window` 4 pt inside `field`'s edges, so inside a bezel, each
/// color with its count.
fn pixels(window: &NSWindow, field: &NSView) -> HashMap<[u8; 4], usize> {
    let content = window.contentView().expect("a content view");
    let bounds = content.bounds();
    let rep = content
        .bitmapImageRepForCachingDisplayInRect(bounds)
        .expect("a bitmap of the window");
    content.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
    let rep = rep
        .bitmapImageRepByConvertingToColorSpace_renderingIntent(
            &NSColorSpace::sRGBColorSpace(),
            NSColorRenderingIntent::Default,
        )
        .expect("an sRGB bitmap");
    let scale = rep.pixelsHigh() as f64 / bounds.size.height;
    let r = field.convertRect_toView(field.bounds(), Some(&*content));
    let top = if content.isFlipped() {
        r.origin.y
    } else {
        bounds.size.height - r.origin.y - r.size.height
    };
    let px = |v: f64| (v * scale) as isize;
    let (x0, x1) = (px(r.origin.x + 4.0), px(r.origin.x + r.size.width - 4.0));
    let (y0, y1) = (px(top + 4.0), px(top + r.size.height - 4.0));
    let q = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let mut counts = HashMap::new();
    for y in y0..y1 {
        for x in x0..x1 {
            // The components are the pixel's own. The color's space is not the
            // bitmap's, so converting the color would change them.
            if let Some(c) = rep.colorAtX_y(x, y) {
                let key = [
                    q(c.redComponent()),
                    q(c.greenComponent()),
                    q(c.blueComponent()),
                    q(c.alphaComponent()),
                ];
                *counts.entry(key).or_insert(0) += 1;
            }
        }
    }
    counts
}

/// A pixel color and the opaque color it shows.
struct Common {
    key: [u8; 4],
    color: [f64; 3],
}

/// The most common of `counts` other than `but`, over the opaque `under`.
fn common(counts: &HashMap<[u8; 4], usize>, but: Option<[u8; 4]>, under: [f64; 3]) -> Common {
    let (key, _) = counts
        .iter()
        .filter(|(k, _)| Some(**k) != but)
        .max_by_key(|(_, n)| **n)
        .expect("a second color in the field");
    Common {
        key: *key,
        color: over(key.map(|v| f64::from(v) / 255.0), under),
    }
}

/// Draws `field`'s text through `draw` with no text, then as full blocks,
/// whose pixels are the ink without a glyph's anti-aliasing, and checks the ink
/// against the pixels behind it, against `color` and, unless `color` is that
/// itself, against `text`, the color of ordinary text there. The window's bitmap leaves the window background
/// transparent.
fn reads(
    window: &NSWindow,
    field: &NSView,
    draw: impl Fn(Option<&str>),
    color: &NSColor,
    text: &NSColor,
    what: &str,
) {
    let appearance = field.effectiveAppearance();
    let base = resolved(&appearance, &NSColor::windowBackgroundColor());
    let base = [base[0], base[1], base[2]];
    draw(None);
    let fill = common(&pixels(window, field), None, base);
    draw(Some(&"\u{2588}".repeat(4)));
    let ink = common(&pixels(window, field), Some(fill.key), base).color;
    // The color the program set, perhaps before the theme switch.
    let own = over(resolved(&appearance, color), fill.color);
    let ordinary = resolved(&appearance, text);
    let plain = resolved(&appearance, color) == ordinary;
    let text = over(ordinary, fill.color);
    let (reads, apart) = (ratio(ink, fill.color), ratio(ink, text));
    // AppKit draws its translucent label color, and with Increase Contrast a
    // button's tint, more strongly than set.
    let set = ratio(own, fill.color);
    assert!(
        reads > set / 1.05,
        "{what}: {reads:.2}:1, its color {set:.2}:1"
    );
    let behind = fill.color.map(|v| (v * 255.0).round());
    println!("  {what}: {reads:.2}:1 on {behind:?}, {apart:.2}:1 to ordinary text");
    assert!(reads >= MIN, "{what} reads {reads:.2}:1");
    assert!(
        plain || apart >= APART,
        "{what}: {apart:.2}:1 to ordinary text"
    );
}

/// [`reads`] for `field`'s placeholder, with the field empty for the check.
fn check(window: &NSWindow, field: &NSTextField, what: &str) {
    let shown = sys::placeholder::text(field).expect("a placeholder");
    let color = sys::placeholder::color(field).expect("a placeholder color");
    let text = field.textColor().expect("a text color");
    let entered = field.stringValue();
    field.setStringValue(&NSString::from_str(""));
    reads(
        window,
        field,
        |t| sys::placeholder::set(field, t),
        &color,
        &text,
        &format!("{what} placeholder {shown:?}"),
    );
    sys::placeholder::set(field, Some(&shown));
    field.setStringValue(&entered);
}

/// [`reads`] for a label.
fn check_label(window: &NSWindow, label: &NSTextField, what: &str) {
    assert!(!label.isHiddenOrHasHiddenAncestor(), "{what} label shows");
    let shown = label.stringValue();
    let color = label.textColor().expect("a text color");
    reads(
        window,
        label,
        |t| label.setStringValue(&NSString::from_str(t.unwrap_or(""))),
        &color,
        &NSColor::labelColor(),
        &format!("{what} label {:?}", shown.to_string()),
    );
    label.setStringValue(&shown);
}

/// [`reads`] for the project link of the About sheet.
fn check_link(f: &Fixture, what: &str) {
    (f.app.frame.run)(CommandId::About);
    let about = sheet(&f.app.frame.window).expect("About opens");
    let link = find::<NSButton>(&about)
        .into_iter()
        .find(|b| b.title().to_string() == PROJECT_URL)
        .expect("the project link");
    let color = link.contentTintColor().expect("a link color");
    reads(
        &about,
        &link,
        |t| link.setTitle(&NSString::from_str(t.unwrap_or(""))),
        &color,
        &NSColor::labelColor(),
        &format!("{what} link"),
    );
    end_sheets(&f.app.frame.window);
}

/// Checks each placeholder, hint, error and status label of both windows, the
/// About link and the placeholder of the two filter dialogs.
fn check_all(f: &Fixture, s: &SendFixture, what: &str) {
    let (r, w) = (&f.app.frame.window, &f.app.w);
    for field in [&*w.port, &*w.allow, &*w.staging] {
        check(r, field, &format!("Receive, {what},"));
    }
    let status = &f.app.frame;
    let status = [&*status.indicator.word, &*status.status];
    for label in [&*w.cap, &*w.no_open, &*w.allow_error]
        .into_iter()
        .chain(status)
    {
        check_label(r, label, &format!("Receive, {what},"));
    }
    check_link(f, &format!("Receive, {what},"));
    let (window, w) = (&s.app.frame.window, &s.app.w);
    check(window, &w.port, &format!("Send, {what},"));
    check_label(window, &w.hint, &format!("Send, {what},"));
    for id in [CommandId::KeyboardShortcuts, CommandId::CommandPalette] {
        (s.app.frame.run)(id);
        let dialog = sheet(&s.app.frame.window).unwrap_or_else(|| panic!("{id:?} opens"));
        // The filter's editor covers the field while it has the focus.
        dialog.makeFirstResponder(None);
        drain();
        let filter = find::<NSTextField>(&dialog)
            .into_iter()
            .find(|t| sys::placeholder::text(t).is_some())
            .expect("a filter field");
        check(&dialog, &filter, &format!("{id:?}, {what},"));
        end_sheets(&s.app.frame.window);
    }
}

pub fn every_colored_text_reads_at_4_5_to_1() {
    let f = fixture("recv-cue");
    let s = send_fixture("send-cue");
    let landing = f.dir.path().join("in");
    f.app
        .frame
        .shell
        .with("test-fields", |c| c.set_landing(Some(landing)));
    wait_for(|| {
        holds(
            sys::placeholder::text(&f.app.w.staging).is_some(),
            true,
            "the Staging folder placeholder",
        )
    });
    let window = &f.app.frame.window;
    assert!(sys::type_text(window, &f.app.w.allow, "192.0.2.300"));
    wait_for(|| {
        holds(
            f.app.w.allow_error.isHidden(),
            false,
            "the Allow from error hidden",
        )
    });
    // The field's editor covers it while it has the focus.
    window.makeFirstResponder(None);
    let strong = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast();
    println!("  Increase Contrast is {strong}");
    // The same windows throughout, so each hint follows the switch.
    for id in [
        CommandId::ThemeLight,
        CommandId::ThemeDark,
        CommandId::ThemeLight,
        CommandId::ThemeSystem,
    ] {
        (f.app.frame.run)(id);
        let dark = match id {
            CommandId::ThemeSystem => sys::app_is_dark(),
            id => id == CommandId::ThemeDark,
        };
        wait_theme(&f.app.frame.content, dark);
        wait_theme(&s.app.frame.content, dark);
        check_all(&f, &s, &format!("{id:?}"));
    }
}

pub fn a_long_staging_placeholder_is_cut_at_the_end() {
    for id in [CommandId::ThemeLight, CommandId::ThemeDark] {
        let f = fixture("recv-cueclip");
        let w = &f.app.w;
        (f.app.frame.run)(id);
        let landing = f.dir.path().join("x".repeat(200));
        f.app
            .frame
            .shell
            .with("test-fields", |c| c.set_landing(Some(landing.clone())));
        wait_theme(&f.app.frame.content, id == CommandId::ThemeDark);
        wait_for(|| {
            let wide = w
                .staging
                .placeholderAttributedString()
                .is_some_and(|v| v.size().width > w.staging.frame().size.width);
            holds(
                wide,
                true,
                &format!("{id:?}: a placeholder wider than its field"),
            )
        });
        assert_eq!(
            sys::placeholder::line_break(&w.staging),
            Some(NSLineBreakMode::ByTruncatingTail),
            "{id:?}"
        );
        (f.app.frame.run)(CommandId::ThemeLight);
    }
}
