//! Row layout of child controls in pixels, sized from the window's font so
//! zoom and DPI scale every row.

use crate::sys::gdi::{self, Font};
use crate::sys::{Hwnd, Rect};

/// Sizes taken from the font.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Metrics {
    /// Text height.
    pub text: i32,
    /// Height of an edit, button or combo box row.
    pub line: i32,
    /// Space between controls.
    pub gap: i32,
    /// Margin around the window's content.
    pub pad: i32,
}

impl Metrics {
    /// The metrics of `font` on `hwnd`.
    pub fn of(hwnd: Hwnd, font: &Font) -> Metrics {
        let (_, text) = gdi::measure(hwnd, font, "Ag");
        let text = text.max(8);
        // A single-line edit draws its text below its border and a 1 px
        // margin whatever its height, and the border scales with the DPI
        // but not the zoom. A row of the edit's natural height centers
        // label and button text on the edit's text line.
        let inset = gdi::edge(hwnd.dpi()).saturating_add(1);
        Metrics {
            text,
            line: text.saturating_add(inset.saturating_mul(2)),
            gap: text / 2,
            pad: text.saturating_mul(3) / 4,
        }
    }

    /// The width of a button showing `text` (and an icon when `icon`).
    pub fn button(&self, hwnd: Hwnd, font: &Font, text: &str, icon: bool) -> i32 {
        let (w, _) = gdi::measure(hwnd, font, &qconvoy_app::keymap::display(text));
        let extra = if icon { self.text.saturating_mul(2) } else { 0 };
        w.saturating_add(self.text.saturating_mul(2))
            .saturating_add(extra)
            .max(self.text.saturating_mul(5))
    }

    /// The width of a label showing `text`.
    pub fn label(&self, hwnd: Hwnd, font: &Font, text: &str) -> i32 {
        gdi::measure(hwnd, font, text).0.saturating_add(self.gap)
    }
}

/// How wide one control in a row is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Width {
    /// Exactly this many pixels.
    Fixed(i32),
    /// A share of what the fixed controls leave.
    Fill,
}

/// Places `items` left to right in the band `x..x + w` at `y`, `h` high,
/// `gap` apart; fill controls share the rest equally. A label is placed a
/// little lower so its text lines up with the field beside it.
pub fn row(items: &[(Hwnd, Width)], x: i32, y: i32, w: i32, h: i32, gap: i32) -> Vec<Rect> {
    let fixed: i32 = items
        .iter()
        .map(|(_, wd)| match wd {
            Width::Fixed(px) => *px,
            Width::Fill => 0,
        })
        .sum();
    let gaps = gap.saturating_mul(i32::try_from(items.len().saturating_sub(1)).unwrap_or(0));
    let fills =
        i32::try_from(items.iter().filter(|(_, wd)| *wd == Width::Fill).count()).unwrap_or(0);
    let share = if fills > 0 {
        (w.saturating_sub(fixed).saturating_sub(gaps) / fills).max(0)
    } else {
        0
    };
    let mut at = x;
    let mut out = Vec::with_capacity(items.len());
    for (hwnd, wd) in items {
        let width = match wd {
            Width::Fixed(px) => *px,
            Width::Fill => share,
        };
        let r = Rect {
            x: at,
            y,
            w: width,
            h,
        };
        if !hwnd.is_none() {
            hwnd.place(r);
        }
        out.push(r);
        at = at.saturating_add(width).saturating_add(gap);
    }
    out
}

/// The width of the fixed `items` placed `gap` apart.
pub fn span(items: &[(Hwnd, Width)], gap: i32) -> i32 {
    items
        .iter()
        .map(|(_, w)| match w {
            Width::Fixed(px) => px.saturating_add(gap),
            Width::Fill => 0,
        })
        .sum::<i32>()
        .saturating_sub(gap)
        .max(0)
}

/// Places a label in a row's band, centered on the field height.
pub fn label(hwnd: Hwnd, x: i32, y: i32, w: i32, m: &Metrics) {
    let dy = (m.line.saturating_sub(m.text)) / 2;
    hwnd.place(Rect {
        x,
        y: y.saturating_add(dy),
        w,
        h: m.text.saturating_add(2),
    });
}
