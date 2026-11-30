//! The connection indicator at the left of the status row: a dot in the
//! state's color, drawn into a memory texture with the circle of
//! `assets/icons/ui/dot.svg` so it shows without an SVG loader, and a label
//! showing the state word, both with [`catalog::connection_hint`] as tooltip. The
//! label's accessible name is [`catalog::connection_name`], so each change
//! reaches AT-SPI as a name change; GTK 4.12 has no call that announces
//! one change and not another.

use std::cell::Cell;

use gtk4::prelude::*;
use gtk4::{gdk, glib};
use qconvoy_app::catalog;
use qconvoy_app::connection::Connection;
use qconvoy_app::keymap::Program;

/// The dot's side in texture pixels: twice its 16 px size, for a scale
/// factor of 2.
const SIDE: usize = 32;
/// The radius of `dot.svg`'s circle (5.5 of 16) at [`SIDE`].
const RADIUS: f64 = 11.0;

/// The dot and the word of one window.
pub struct Indicator {
    /// The dot.
    pub dot: gtk4::Image,
    /// The state word.
    pub word: gtk4::Label,
    program: Program,
    state: Cell<Option<Connection>>,
    dark: Cell<bool>,
}

/// The dot in `rgb` as premultiplied B, G, R, A rows, the edge pixels
/// covered by a 4 by 4 sample grid.
pub fn dot_pixels(rgb: u32) -> Vec<u8> {
    let center = SIDE as f64 / 2.0;
    let mut out = Vec::with_capacity(SIDE * SIDE * 4);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let inside = (0..16)
                .filter(|k| {
                    let dx = x as f64 + (f64::from(k % 4) + 0.5) / 4.0 - center;
                    let dy = y as f64 + (f64::from(k / 4) + 0.5) / 4.0 - center;
                    dx * dx + dy * dy <= RADIUS * RADIUS
                })
                .count();
            let a = (inside * 255 / 16) as u32;
            let ch = |shift: u32| (((rgb >> shift) & 0xff) * a / 255) as u8;
            out.extend_from_slice(&[ch(0), ch(8), ch(16), a as u8]);
        }
    }
    out
}

impl Indicator {
    /// An indicator for `program`, showing nothing until [`Self::set`].
    pub fn new(program: Program) -> Indicator {
        let dot = gtk4::Image::builder()
            .accessible_role(gtk4::AccessibleRole::Presentation)
            .pixel_size(16)
            .build();
        // As wide as the widest word, so the message does not move.
        let widest = Connection::ALL
            .iter()
            .map(|c| catalog::connection_word(program, *c).chars().count())
            .max()
            .unwrap_or(0);
        let word = gtk4::Label::builder()
            .xalign(0.0)
            .width_chars(i32::try_from(widest).unwrap_or(0))
            .build();
        Indicator {
            dot,
            word,
            program,
            state: Cell::new(None),
            dark: Cell::new(false),
        }
    }

    /// The state shown; `None` before the controller's first render.
    pub fn state(&self) -> Option<Connection> {
        self.state.get()
    }

    /// Shows `state`.
    pub fn set(&self, state: Connection) {
        self.state.set(Some(state));
        self.word
            .set_text(catalog::connection_word(self.program, state));
        let hint = catalog::connection_hint(self.program, state);
        self.word.update_property(&[
            gtk4::accessible::Property::Label(&catalog::connection_name(self.program, state)),
            gtk4::accessible::Property::Description(hint),
        ]);
        self.word.set_tooltip_text(Some(hint));
        self.dot.set_tooltip_text(Some(hint));
        self.redraw(self.dark.get());
    }

    /// Draws the dot again for a light or a dark theme.
    pub fn redraw(&self, dark: bool) {
        self.dark.set(dark);
        let Some(state) = self.state.get() else {
            return;
        };
        let bytes = glib::Bytes::from_owned(dot_pixels(state.rgb(dark)));
        let texture = gdk::MemoryTexture::new(
            SIDE as i32,
            SIDE as i32,
            gdk::MemoryFormat::B8g8r8a8Premultiplied,
            &bytes,
            SIDE * 4,
        );
        self.dot.set_paintable(Some(&texture));
    }
}
