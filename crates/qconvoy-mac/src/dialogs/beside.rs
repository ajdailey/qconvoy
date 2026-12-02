//! The icon-and-column row of a sheet: a square view in a left column, top
//! aligned, and beside it one column of views, left aligned, each at its own
//! size.

use objc2::rc::Retained;
use objc2_app_kit::NSView;

use crate::widgets;

/// The space between the square view and the column, in spacing units
/// (`layout.md` group spacing).
const GROUP: f64 = 2.0;

/// A square view and the column beside it.
pub struct Beside {
    /// The square view.
    pub lead: Retained<NSView>,
    /// Its side at 100 % zoom, points.
    pub side: f64,
    /// The column top to bottom, each view with its gap above in spacing
    /// units; the first view's gap is not used.
    pub column: Vec<(Retained<NSView>, f64)>,
}

impl Beside {
    /// Every view of the row.
    pub fn views(&self) -> impl Iterator<Item = &Retained<NSView>> {
        std::iter::once(&self.lead).chain(self.column.iter().map(|(v, _)| v))
    }

    /// The row's width and height at the zoom.
    pub fn size(&self) -> (f64, f64) {
        let u = widgets::unit();
        let side = widgets::scaled(self.side);
        let (mut w, mut h) = (0.0_f64, 0.0);
        for (i, (v, gap)) in self.column.iter().enumerate() {
            let s = widgets::fit(v);
            w = w.max(s.width);
            if i > 0 {
                h += gap * u;
            }
            h += s.height;
        }
        (side + GROUP * u + w, side.max(h))
    }

    /// Places the views with the row's top left at `x`, `y`.
    pub fn place(&self, x: f64, y: f64) {
        let u = widgets::unit();
        let side = widgets::scaled(self.side);
        widgets::place(&self.lead, x, y, side, side);
        let left = x + side + GROUP * u;
        let mut at = y;
        for (i, (v, gap)) in self.column.iter().enumerate() {
            if i > 0 {
                at += gap * u;
            }
            let s = widgets::fit(v);
            widgets::place(v, left, at, s.width, s.height);
            at += s.height;
        }
    }
}
