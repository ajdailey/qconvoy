//! The connection indicator at the left of the status row: a dot and a
//! state word. The controller computes the state; the word, accessible name
//! and tooltip come from [`crate::catalog`], the dot colors from here, so
//! every frontend draws the same ones.

/// The indicator's state; each has one dot color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    /// Grey: Send has no batch or test running and the last one did not
    /// fail to connect; Receive is stopped.
    Idle,
    /// Amber: Send is connecting; Receive is starting.
    Pending,
    /// Green: a Send delivery has an established session; Receive is
    /// listening.
    Up,
    /// Red: the last connection or start failed.
    Failed,
}

impl Connection {
    /// Every state.
    pub const ALL: [Connection; 4] = [
        Connection::Idle,
        Connection::Pending,
        Connection::Up,
        Connection::Failed,
    ];

    /// The dot color as `0xRRGGBB` on a light or a dark background. Each
    /// is at least 3:1 against the window backgrounds of both frontends
    /// (WCAG 1.4.11; tested below).
    pub fn rgb(self, dark: bool) -> u32 {
        match (self, dark) {
            (Connection::Idle, false) => 0x6e6e6e,
            (Connection::Pending, false) => 0xb06000,
            (Connection::Up, false) => 0x1a7f37,
            (Connection::Failed, false) => 0xc42b1c,
            (Connection::Idle, true) => 0x9a9a9a,
            (Connection::Pending, true) => 0xf0a030,
            (Connection::Up, true) => 0x3fb950,
            (Connection::Failed, true) => 0xff6b5b,
        }
    }

    /// [`Self::rgb`] as `#rrggbb`.
    pub fn css(self, dark: bool) -> String {
        format!("#{:06x}", self.rgb(dark))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn luminance(rgb: u32) -> f64 {
        let channel = |shift: u32| {
            let c = f64::from((rgb >> shift) & 0xff) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    }

    /// The WCAG contrast of `a` and `b`.
    pub(crate) fn contrast(a: u32, b: u32) -> f64 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn every_dot_reads_against_both_frontends_backgrounds() {
        // Win32 COLOR_BTNFACE and OBERON's measured window, GTK's light
        // window and view; Win32's dark window and field, GTK's dark window.
        let light = [0xf0f0f0, 0xf9f9f9, 0xfafafa, 0xffffff];
        let dark = [0x202020, 0x242424, 0x2b2b2b];
        for c in Connection::ALL {
            for bg in light {
                let r = contrast(c.rgb(false), bg);
                assert!(r >= 3.0, "{c:?} light on {bg:06x}: {r:.2}");
            }
            for bg in dark {
                let r = contrast(c.rgb(true), bg);
                assert!(r >= 3.0, "{c:?} dark on {bg:06x}: {r:.2}");
            }
        }
        assert_eq!(Connection::Up.css(false), "#1a7f37");
    }
}
