//! The connection indicator at the left of the status row: a dot in the
//! state's color and a label showing the state word, both with
//! [`catalog::connection_hint`] as tooltip. The word's accessible name is
//! [`catalog::connection_name`]; a change the operator did not start is
//! announced to VoiceOver. The dot is hidden from accessibility.

use std::cell::Cell;

use objc2::rc::Retained;
use objc2_app_kit::{NSAccessibility, NSImageView, NSTextField};
use objc2_foundation::NSString;
use qconvoy_app::catalog;
use qconvoy_app::connection::Connection;
use qconvoy_app::keymap::Program;

use crate::{icons, sys, widgets};

/// The dot and the word of one window.
pub struct Indicator {
    /// The dot.
    pub dot: Retained<NSImageView>,
    /// The state word.
    pub word: Retained<NSTextField>,
    program: Program,
    state: Cell<Option<Connection>>,
    dark: Cell<bool>,
}

impl Indicator {
    /// An indicator for `program`, showing nothing until [`Self::set`].
    pub fn new(program: Program) -> Indicator {
        let dot = NSImageView::new(sys::mtm());
        dot.setAccessibilityElement(false);
        let word = widgets::label("");
        Indicator {
            dot,
            word,
            program,
            state: Cell::new(None),
            dark: Cell::new(false),
        }
    }

    /// The width of the program's widest word at the zoom.
    pub fn word_width(&self) -> f64 {
        let shown = self.word.stringValue();
        let widest = Connection::ALL
            .iter()
            .map(|c| {
                self.word
                    .setStringValue(&NSString::from_str(catalog::connection_word(
                        self.program,
                        *c,
                    )));
                widgets::fit(&self.word).width
            })
            .fold(0.0, f64::max);
        self.word.setStringValue(&shown);
        widest
    }

    /// The state shown; `None` before the controller's first render.
    pub fn state(&self) -> Option<Connection> {
        self.state.get()
    }

    /// Shows `state`; with `announce`, VoiceOver speaks its name.
    pub fn set(&self, state: Connection, announce: bool) {
        self.state.set(Some(state));
        let hint = catalog::connection_hint(self.program, state);
        let name = catalog::connection_name(self.program, state);
        widgets::set_text(&self.word, catalog::connection_word(self.program, state));
        self.word
            .setAccessibilityLabel(Some(&NSString::from_str(&name)));
        widgets::tip(&self.word, hint);
        widgets::tip(&self.dot, hint);
        self.redraw(self.dark.get());
        if announce {
            sys::announce(&self.word, &name);
        }
    }

    /// Draws the dot for a light or a dark appearance.
    pub fn redraw(&self, dark: bool) {
        self.dark.set(dark);
        if let Some(state) = self.state.get() {
            self.dot.setImage(icons::dot(state.rgb(dark)).as_deref());
        }
    }
}
