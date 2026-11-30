//! The connection indicator at the left of the status row: an image static
//! showing `assets/icons/ui/dot.svg` in the state's color and a label
//! showing the state word. The label's accessible name is
//! [`catalog::connection_name`]; both show [`catalog::connection_hint`].

use std::cell::{Cell, RefCell};

use qconvoy_app::catalog;
use qconvoy_app::connection::Connection;
use qconvoy_app::keymap::Program;

use crate::sys::controls::{self, Kind, Tips};
use crate::sys::gdi::{Font, Icon as HIcon};
use crate::sys::{Hwnd, svg, theme};

/// The dot SVG; `currentColor` takes the state's color.
const DOT: &str = include_str!("../../../assets/icons/ui/dot.svg");

/// The dot and the word of one window.
pub struct Indicator {
    /// The dot.
    pub dot: Hwnd,
    /// The state word.
    pub word: Hwnd,
    program: Program,
    state: Cell<Option<Connection>>,
    /// The icon the dot shows; the static does not own it.
    icon: RefCell<Option<HIcon>>,
}

impl Indicator {
    /// Creates the dot `dot_id` and the word `word_id` in `window`.
    pub fn new(window: Hwnd, program: Program, (dot_id, word_id): (u16, u16)) -> Indicator {
        Indicator {
            dot: controls::create(window, Kind::Image, dot_id, ""),
            word: controls::create(window, Kind::Text, word_id, ""),
            program,
            state: Cell::new(None),
            icon: RefCell::new(None),
        }
    }

    /// The state shown; `None` before the controller's first render.
    pub fn state(&self) -> Option<Connection> {
        self.state.get()
    }

    /// Shows `state` with a dot `side` px square for the theme; with
    /// `announce`, a screen reader speaks the new name.
    pub fn set(&self, state: Connection, dark: bool, side: i32, tips: &Tips, announce: bool) {
        self.state.set(Some(state));
        self.word
            .set_text(catalog::connection_word(self.program, state));
        let name = catalog::connection_name(self.program, state);
        theme::set_accessible_name(self.word, &name);
        let hint = catalog::connection_hint(self.program, state);
        tips.set(self.dot, hint);
        tips.set(self.word, hint);
        self.redraw(dark, side);
        if announce {
            theme::announce(self.word, &name);
        }
    }

    /// Draws the dot again for the theme and `side`, after a switch, a
    /// zoom or a DPI change.
    pub fn redraw(&self, dark: bool, side: i32) {
        let Some(state) = self.state.get() else {
            return;
        };
        let text = DOT.replace("currentColor", &state.css(dark));
        let icon = svg::render(&text, 16.0, side)
            .map_err(|e| log::warn!("indicator dot not rendered: {e}"))
            .ok()
            .and_then(|p| HIcon::new(&p));
        if let Some(i) = &icon {
            controls::set_image(self.dot, i);
        }
        // The old icon goes after the static holds the new one.
        *self.icon.borrow_mut() = icon;
    }

    /// The width of the widest state word in `font`, so the message does
    /// not move when the word changes.
    pub fn word_width(&self, window: Hwnd, font: &Font, m: &crate::layout::Metrics) -> i32 {
        Connection::ALL
            .iter()
            .map(|c| m.label(window, font, catalog::connection_word(self.program, *c)))
            .max()
            .unwrap_or(0)
    }
}
