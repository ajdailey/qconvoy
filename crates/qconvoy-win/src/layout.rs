//! Row layout of child controls in pixels, sized from the window's font so
//! zoom and DPI scale every row.

use crate::sys::gdi::{self, Font};
use crate::sys::{Hwnd, Rect};

/// Table rows, header included, that a window's least size shows.
pub const TABLE_ROWS: i32 = 5;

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
            pad: text,
        }
    }

    /// The width of a button showing `text` (and an icon when `icon`).
    pub fn button(&self, hwnd: Hwnd, font: &Font, text: &str, icon: bool) -> i32 {
        let (w, _) = gdi::measure(hwnd, font, &qconvoy_app::keymap::display(text));
        // The icon and the space after it (`Icons::with_button`).
        let side = gdi::small_icon(hwnd.dpi());
        let extra = if icon {
            side.saturating_add(side / 2)
        } else {
            0
        };
        w.saturating_add(self.text.saturating_mul(2))
            .saturating_add(extra)
            .max(self.text.saturating_mul(5))
    }

    /// The width of a label showing `text`, with 2 px for rounding.
    pub fn label(&self, hwnd: Hwnd, font: &Font, text: &str) -> i32 {
        gdi::measure(hwnd, font, text).0.saturating_add(2)
    }

    /// The width of a drop-down showing its widest item of `items`: the
    /// text, the drop button and the borders at `hwnd`'s DPI.
    pub fn combo(&self, hwnd: Hwnd, font: &Font, items: &[String]) -> i32 {
        let widest = items
            .iter()
            .map(|t| self.label(hwnd, font, t))
            .max()
            .unwrap_or(0);
        let edges = gdi::edge(hwnd.dpi()).saturating_mul(2);
        widest
            .saturating_add(gdi::scroll_width(hwnd.dpi()))
            .saturating_add(edges)
            .saturating_add(self.gap)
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

/// A form row: `field` shortened so it and the inline `pair` (a label and
/// its narrow field) end `column` px from the row's start, the field
/// column's edge; `after` starts the button column.
pub fn inline(
    field: Hwnd,
    column: i32,
    pair: &[(Hwnd, Width)],
    after: &[(Hwnd, Width)],
    gap: i32,
) -> Vec<(Hwnd, Width)> {
    let field_w = column
        .saturating_sub(span(pair, gap))
        .saturating_sub(gap)
        .max(gap);
    let mut items = vec![(field, Width::Fixed(field_w))];
    items.extend_from_slice(pair);
    items.extend_from_slice(after);
    items.push((Hwnd::NONE, Width::Fill));
    items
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

/// Sizes `table`'s columns, each `(title, sample)`: the one at `fill`
/// takes the width the others leave; each other fits the wider of its title
/// and its sample, plus a gap on each side.
pub fn fit_columns(table: Hwnd, font: &Font, m: &Metrics, columns: &[(&str, &str)], fill: usize) {
    let widths: Vec<i32> = columns
        .iter()
        .map(|(title, sample)| {
            let (t, _) = gdi::measure(table, font, title);
            let (s, _) = gdi::measure(table, font, sample);
            t.max(s).saturating_add(m.gap.saturating_mul(2))
        })
        .collect();
    let others: i32 = widths
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != fill)
        .map(|(_, w)| *w)
        .sum();
    let spare = table.client_size().0.saturating_sub(others);
    for (i, w) in widths.iter().enumerate() {
        let w = if i == fill {
            spare.max(m.text.saturating_mul(6))
        } else {
            *w
        };
        crate::sys::controls::set_column_width(table, i, w);
    }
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
