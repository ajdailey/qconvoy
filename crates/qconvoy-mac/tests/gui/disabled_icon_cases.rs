//! The drawn contrast of a disabled button's icon beside that of its text, in
//! Light and Dark and, on a GitHub runner, both with Increase Contrast.

use std::collections::HashMap;

use objc2_app_kit::{
    NSAppearanceCustomization, NSButton, NSColor, NSColorRenderingIntent, NSColorSpace,
};
use objc2_foundation::{NSRect, NSSize, NSString};
use qconvoy_app::catalog;
use qconvoy_app::keymap::{CommandId, display};
use qconvoy_mac::sys;

use super::harness::*;
use super::placeholder_cases::{over, ratio, resolved};
use super::plumbing_cases::find;

/// The contrast an icon needs, unless its text has less.
const MIN: f64 = 3.0;

/// Part of the text's contrast an icon needs where the text is below [`MIN`]:
/// its thinner strokes lose a little to anti-aliasing.
const OF_TEXT: f64 = 0.9;

/// Pixels per point, so a stroke has pixels without anti-aliasing.
const SCALE: f64 = 4.0;

/// The fewest pixels of a color that count as ink.
const INK: usize = 30;

/// The contrast with the bezel of what `button` draws on it.
fn drawn(button: &NSButton) -> f64 {
    let bounds = button.bounds();
    let size = NSSize::new(bounds.size.width * SCALE, bounds.size.height * SCALE);
    let rep = button
        .bitmapImageRepForCachingDisplayInRect(NSRect::new(bounds.origin, size))
        .expect("a bitmap of the button");
    rep.setSize(bounds.size);
    button.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
    let rep = rep
        .bitmapImageRepByConvertingToColorSpace_renderingIntent(
            &NSColorSpace::sRGBColorSpace(),
            NSColorRenderingIntent::Default,
        )
        .expect("an sRGB bitmap");
    let (w, h) = (rep.pixelsWide(), rep.pixelsHigh());
    // Inside the bezel's border.
    let inset = (6.0 * h as f64 / bounds.size.height) as isize;
    let q = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let mut counts: HashMap<[u8; 4], usize> = HashMap::new();
    for y in inset..h - inset {
        for x in inset..w - inset {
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
    let base = resolved(
        &button.effectiveAppearance(),
        &NSColor::windowBackgroundColor(),
    );
    let shown = |k: &[u8; 4]| over(k.map(|v| f64::from(v) / 255.0), [base[0], base[1], base[2]]);
    let (bezel, _) = counts.iter().max_by_key(|(_, n)| **n).expect("a bezel");
    let bezel = shown(bezel);
    counts
        .iter()
        .filter(|(_, n)| **n >= INK)
        .map(|(k, _)| ratio(shown(k), bezel))
        .fold(1.0, f64::max)
}

/// [`drawn`] of `button`'s icon alone.
fn icon(button: &NSButton) -> f64 {
    let title = button.title();
    button.setTitle(&NSString::from_str(""));
    let r = drawn(button);
    button.setTitle(&title);
    r
}

/// [`drawn`] of `button`'s text alone.
fn text(button: &NSButton) -> f64 {
    let image = button.image();
    button.setImage(None);
    let r = drawn(button);
    button.setImage(image.as_deref());
    r
}

/// The alpha of a disabled control's text in `button`, which differs with
/// Increase Contrast.
fn disabled_alpha(button: &NSButton) -> f64 {
    resolved(
        &button.effectiveAppearance(),
        &NSColor::disabledControlTextColor(),
    )[3]
}

/// Turns Increase Contrast on or off and waits until `button` follows.
fn switch_contrast(on: bool, button: &NSButton) {
    if sys::increase_contrast() == on {
        return;
    }
    let before = disabled_alpha(button);
    assert!(sys::set_increase_contrast(on), "no Increase Contrast call");
    wait_for(|| holds(sys::increase_contrast(), on, "Increase Contrast"));
    wait_for(|| {
        holds(
            (disabled_alpha(button) - before).abs() > 0.01,
            true,
            "a new disabled text color",
        )
    });
    drain();
}

/// Sets Increase Contrast back to its value at the start.
struct Restore(bool);

impl Drop for Restore {
    fn drop(&mut self) {
        if sys::increase_contrast() != self.0 {
            sys::set_increase_contrast(self.0);
            pump_until(WAIT, || sys::increase_contrast() == self.0);
        }
    }
}

pub fn disabled_icons_read_as_their_text_does() {
    let f = fixture("recv-icons");
    let s = send_fixture("send-icons");
    let w = &f.app.w;
    (f.app.frame.run)(CommandId::ShowLog);
    let log = sheet(&f.app.frame.window).expect("Show Log opens");
    let copy = find::<NSButton>(&log)
        .into_iter()
        .find(|b| b.title().to_string() == display(catalog::DIALOG_COPY))
        .expect("the log's Copy button");
    let buttons: [(&str, &NSButton); 4] = [
        ("Copy Path", &w.copy_path),
        ("the staging clear button", &w.staging_reset),
        ("Send", &s.app.w.send),
        ("Copy in Show Log", &copy),
    ];
    // The setting is the whole session's, so only a throwaway one changes.
    let start = Restore(sys::increase_contrast());
    let contrasts = if std::env::var_os("GITHUB_ACTIONS").is_some() {
        vec![false, true]
    } else {
        println!("  only Increase Contrast {} checked", start.0);
        vec![start.0]
    };
    // The same windows throughout, so each icon follows the switches.
    let mut low = Vec::new();
    for on in contrasts {
        switch_contrast(on, &w.copy_path);
        for id in [
            CommandId::ThemeLight,
            CommandId::ThemeDark,
            CommandId::ThemeLight,
        ] {
            (f.app.frame.run)(id);
            for view in [
                &*f.app.frame.content,
                &*s.app.frame.content,
                &*log.contentView().expect("a content view"),
            ] {
                wait_theme(view, id == CommandId::ThemeDark);
            }
            let what = format!("{id:?}, Increase Contrast {on}");
            copy.setEnabled(true);
            let enabled = icon(&copy);
            copy.setEnabled(false);
            assert!(!w.copy_path.isEnabled(), "Copy Path is disabled");
            let text = text(&w.copy_path);
            println!("  {what}: text {text:.2}:1, enabled icon {enabled:.2}:1");
            assert!(enabled >= MIN, "{what}: enabled icon {enabled:.2}:1");
            for (name, button) in buttons {
                assert!(!button.isEnabled(), "{name} is disabled");
                let icon = icon(button);
                println!("  {what}: {name}: icon {icon:.2}:1");
                if icon < MIN.min(text * OF_TEXT) {
                    low.push(format!(
                        "{what}: {name}: icon {icon:.2}:1, text {text:.2}:1"
                    ));
                }
            }
        }
    }
    (f.app.frame.run)(CommandId::ThemeSystem);
    assert!(low.is_empty(), "{}", low.join("\n"));
}
