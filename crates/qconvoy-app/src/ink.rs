//! Text colors that carry a meaning, the same on every frontend that colors
//! such text itself.

/// A text whose color is not the toolkit's ordinary text color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ink {
    /// Red: an error beside its field.
    Error,
    /// Blue: a link.
    Link,
    /// Gray: a hint, weaker than ordinary text.
    Hint,
}

impl Ink {
    /// The color as `0xRRGGBB` on a light or a dark background, `strong` with
    /// Increase Contrast. Each reads at 4.5:1 or more on the window and field
    /// backgrounds of the frontends (WCAG 1.4.3; tested below).
    pub fn rgb(self, dark: bool, strong: bool) -> u32 {
        match (self, dark, strong) {
            (Ink::Error, false, false) => 0xb3261e,
            (Ink::Error, false, true) => 0x8c1007,
            (Ink::Error, true, false) => 0xff7b6b,
            (Ink::Error, true, true) => 0xffa095,
            (Ink::Link, false, false) => 0x0058b8,
            (Ink::Link, false, true) => 0x00408a,
            // AppKit strengthens a button's tint with Increase Contrast in
            // Dark; a lighter blue would draw close to ordinary text.
            (Ink::Link, true, _) => 0x6cb0ff,
            (Ink::Hint, false, false) => 0x666666,
            (Ink::Hint, false, true) => 0x4d4d4d,
            (Ink::Hint, true, false) => 0xaaaaaa,
            (Ink::Hint, true, true) => 0xb4b4b4,
        }
    }

    /// [`Self::rgb`] as `#rrggbb`.
    pub fn css(self, dark: bool, strong: bool) -> String {
        format!("#{:06x}", self.rgb(dark, strong))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::tests::contrast;

    #[test]
    fn every_ink_reads_against_the_frontends_backgrounds() {
        // AppKit's tab page and window, GTK's window, and a white field;
        // Win32's dark window, AppKit's dark window and GTK's.
        let light = [0xe5e5e5, 0xececec, 0xf6f5f4, 0xffffff];
        let dark = [0x202020, 0x2d2d2d, 0x323232, 0x353535];
        for ink in [Ink::Error, Ink::Link, Ink::Hint] {
            for strong in [false, true] {
                for (side, grounds) in [(false, light), (true, dark)] {
                    for bg in grounds {
                        let r = contrast(ink.rgb(side, strong), bg);
                        assert!(r >= 4.5, "{ink:?}, strong {strong}, on {bg:06x}: {r:.2}");
                    }
                }
            }
        }
        assert_eq!(Ink::Link.css(false, false), "#0058b8");
    }
}
