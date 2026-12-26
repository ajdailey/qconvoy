//! The Receive window's Allow from row: typed text reaches the controller,
//! an entry that does not parse shows its error in the button column and
//! disables Receive. Every placeholder of both programs reads at 4.5:1 or
//! more on its field in Dark; Light is printed. A placeholder wider than its
//! field is cut at the end.

use std::cell::Cell;
use std::time::Duration;

use block2::RcBlock;
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAttributedStringNSStringDrawing, NSColor,
    NSColorSpace, NSLineBreakMode, NSTextField, NSWindow,
};
use objc2_foundation::NSString;
use qconvoy_app::catalog;
use qconvoy_app::enablement::Reason;
use qconvoy_app::keymap::{CommandId, KeyForm, Program};
use qconvoy_app::labels::{self, Control};
use qconvoy_app::receive::ReceiveControl;
use qconvoy_mac::sys;

use super::harness::*;

pub fn the_allow_row_shows_an_entry_error_and_disables_receive() {
    let f = fixture("recv-allow");
    let (w, window) = (&f.app.w, &f.app.frame.window);
    assert_eq!(
        sys::placeholder::text(&w.allow),
        Some(catalog::ALLOW_ANY.to_string())
    );
    assert!(w.allow_error.isHidden());
    let landing = f.dir.path().join("in");
    let key = key_file(f.dir.path());
    f.app.frame.shell.with("test-fields", |c| {
        c.set_landing(Some(landing.clone()));
        c.set_key_file(Some(key.clone()));
    });
    assert!(pump_until(Duration::from_secs(5), || w.receive.isEnabled()));
    assert!(sys::type_text(
        window,
        &w.allow,
        "192.0.2.0/24, 192.0.2.300"
    ));
    wait_for(|| holds(w.allow_error.isHidden(), false, "the entry error hidden"));
    let shown = "Not an IP address or prefix: 192.0.2.300";
    assert_eq!(text(&w.allow_error), shown);
    assert_eq!(tooltip(&w.allow_error), shown);
    assert!(!w.receive.isEnabled());
    let reason = labels::tooltip(
        Program::Receive,
        Control::Receive(ReceiveControl::Receive),
        KeyForm::Mac,
        Err(Reason::AllowInvalid),
    );
    assert_eq!(tooltip(&w.receive), reason);
    w.allow.setStringValue(&NSString::from_str(""));
    assert!(sys::type_text(window, &w.allow, "2001:db8::/32"));
    wait_for(|| holds(w.allow_error.isHidden(), true, "the entry error hidden"));
    wait_for(|| holds(w.receive.isEnabled(), true, "Receive enabled"));
}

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
fn resolved(appearance: &NSAppearance, color: &NSColor) -> [f64; 4] {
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
fn over(top: [f64; 4], under: [f64; 3]) -> [f64; 3] {
    let a = top[3];
    [0, 1, 2].map(|k| a * top[k] + (1.0 - a) * under[k])
}

/// The contrast of `text` on `field`'s background as `window` shows it: the
/// most common pixel inside the field, drawn over the window background
/// (the bezel fill is translucent in Dark), with `text` resolved for the
/// field's appearance over that. Reading the color, not the glyph pixels,
/// keeps anti-aliasing out of the ratio.
fn contrast_on(window: &NSWindow, field: &NSTextField, text: &NSColor) -> f64 {
    let content = window.contentView().expect("a content view");
    let bounds = content.bounds();
    let rep = content
        .bitmapImageRepForCachingDisplayInRect(bounds)
        .expect("a bitmap of the window");
    content.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
    let scale = rep.pixelsHigh() as f64 / bounds.size.height;
    let r = field.convertRect_toView(field.bounds(), Some(&*content));
    let top = if content.isFlipped() {
        r.origin.y
    } else {
        bounds.size.height - r.origin.y - r.size.height
    };
    // Inside the bezel: 4 pt in from each edge.
    let px = |v: f64| (v * scale) as isize;
    let (x0, x1) = (px(r.origin.x + 4.0), px(r.origin.x + r.size.width - 4.0));
    let (y0, y1) = (px(top + 4.0), px(top + r.size.height - 4.0));
    let srgb = NSColorSpace::sRGBColorSpace();
    let mut counts = std::collections::HashMap::new();
    for y in y0..y1 {
        for x in x0..x1 {
            if let Some(c) = rep
                .colorAtX_y(x, y)
                .and_then(|c| c.colorUsingColorSpace(&srgb))
            {
                let q = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                let key = [
                    q(c.redComponent()),
                    q(c.greenComponent()),
                    q(c.blueComponent()),
                    q(c.alphaComponent()),
                ];
                *counts.entry(key).or_insert(0usize) += 1;
            }
        }
    }
    let fill = counts
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .expect("pixels")
        .0
        .map(|v| f64::from(v) / 255.0);
    let appearance = field.effectiveAppearance();
    let base = resolved(&appearance, &NSColor::windowBackgroundColor());
    let back = over(fill, [base[0], base[1], base[2]]);
    let ink = over(resolved(&appearance, text), back);
    let (lb, li) = (relative_luminance(back), relative_luminance(ink));
    (lb.max(li) + 0.05) / (lb.min(li) + 0.05)
}

/// Prints the contrast of each of `fields` that is empty and shows a
/// placeholder in `window`, and asserts at least `min` where given; returns
/// the placeholders read.
fn assert_placeholders(
    window: &NSWindow,
    fields: &[&NSTextField],
    what: &str,
    min: Option<f64>,
) -> Vec<String> {
    let mut read = Vec::new();
    for field in fields {
        let Some(shown) = sys::placeholder::text(field) else {
            continue;
        };
        if !text(field).is_empty() {
            continue;
        }
        let ratio = contrast_on(
            window,
            field,
            &sys::placeholder::color(field).expect("a placeholder color"),
        );
        println!("  {what} placeholder {shown:?}: {ratio:.2}:1");
        if let Some(min) = min {
            assert!(
                ratio >= min,
                "{what} placeholder {shown:?} reads {ratio:.2}:1"
            );
        }
        read.push(shown);
    }
    read
}

pub fn every_dark_placeholder_reads_at_4_5_to_1() {
    // Light: secondaryLabelColor is under 4.5:1 on the field (measured on
    // the macOS 15 runners), so it is printed only.
    for (theme, id, min) in [
        ("Light", CommandId::ThemeLight, None),
        ("Dark", CommandId::ThemeDark, Some(4.5)),
    ] {
        let f = fixture("recv-cue");
        let (w, window) = (&f.app.w, &f.app.frame.window);
        (f.app.frame.run)(id);
        let landing = f.dir.path().join("in");
        f.app
            .frame
            .shell
            .with("test-fields", |c| c.set_landing(Some(landing.clone())));
        let dark = id == CommandId::ThemeDark;
        wait_theme(&f.app.frame.content, dark);
        // AppKit's own placeholder color, for the record.
        let system = contrast_on(window, &w.allow, &NSColor::placeholderTextColor());
        println!("  {theme} placeholderTextColor: {system:.2}:1");
        let read = assert_placeholders(
            window,
            &[&*w.port, &*w.allow, &*w.staging],
            &format!("Receive {theme}"),
            min,
        );
        assert!(
            read.iter().any(|c| c == catalog::ALLOW_ANY),
            "{theme}: Allow from read"
        );
        let s = send_fixture("send-cue");
        (s.app.frame.run)(id);
        wait_theme(&s.app.frame.content, dark);
        assert_placeholders(
            &s.app.frame.window,
            &[&*s.app.w.port],
            &format!("Send {theme}"),
            min,
        );
        (s.app.frame.run)(CommandId::ThemeLight);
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
