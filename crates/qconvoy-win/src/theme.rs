//! View > Theme on Win32: Light, Dark, and System, which reads Windows' app
//! mode once at start.
//!
//! Dark sets the dark title bar through `DwmSetWindowAttribute`, the
//! system's dark control themes where Windows has one (`DarkMode_Explorer`
//! for buttons, lists and scroll bars, `DarkMode_CFD` for edits and combo
//! boxes, `DarkMode_ItemsView` for list headers), list view colors, and the
//! window, label and field colors through `WM_CTLCOLOR*`. The menu bar and
//! check box text keep the light look: Windows has no documented dark form
//! of either. Light restores every control's default theme.

use qconvoy_app::prefs::Theme;

use crate::sys::gdi::{self, Brush, SysColor};
use crate::sys::theme::{self, ControlTheme};
use crate::sys::window::{ColorKind, Dc};
use crate::sys::{Hwnd, controls};

const DARK_BG: u32 = 0x0020_2020;
const DARK_FIELD: u32 = 0x002b_2b2b;
const DARK_TEXT: u32 = 0x00e6_e6e6;
const DARK_DIM: u32 = 0x00a0_a0a0;

/// True when `theme` draws dark; System reads `system_dark`, the app mode
/// read at start.
pub fn is_dark(theme: Theme, system_dark: bool) -> bool {
    match theme {
        Theme::Light => false,
        Theme::Dark => true,
        Theme::System => system_dark,
    }
}

/// Windows' app mode now: true for dark.
pub fn system_dark() -> bool {
    theme::apps_dark()
}

/// The colors and brushes of one theme.
pub struct Palette {
    dark: bool,
    background: Brush,
    field: Brush,
}

impl Palette {
    /// The palette of a dark or a light theme.
    pub fn new(dark: bool) -> Palette {
        let (bg, field) = if dark {
            (DARK_BG, DARK_FIELD)
        } else {
            let face = gdi::system_color(SysColor::Face);
            (face, 0x00ff_ffff)
        };
        Palette {
            dark,
            background: Brush::solid(bg),
            field: Brush::solid(field),
        }
    }

    /// True for the dark palette.
    pub fn dark(&self) -> bool {
        self.dark
    }

    /// Fills a window's client area.
    pub fn erase(&self, dc: Dc, hwnd: Hwnd) {
        gdi::fill(dc, hwnd, &self.background);
    }

    /// The `WM_CTLCOLOR*` reply; `None` keeps the light default.
    pub fn color(&self, dc: Dc, kind: ColorKind, dim: bool) -> Option<isize> {
        if !self.dark {
            return match kind {
                ColorKind::Static | ColorKind::Button => {
                    let text = if dim {
                        gdi::system_color(SysColor::GrayText)
                    } else {
                        gdi::system_color(SysColor::Text)
                    };
                    gdi::set_colors(dc, text, gdi::system_color(SysColor::Face));
                    Some(self.background.reply())
                }
                ColorKind::Edit | ColorKind::List => None,
            };
        }
        let text = if dim { DARK_DIM } else { DARK_TEXT };
        match kind {
            ColorKind::Static | ColorKind::Button => {
                gdi::set_colors(dc, text, DARK_BG);
                Some(self.background.reply())
            }
            ColorKind::Edit | ColorKind::List => {
                gdi::set_colors(dc, text, DARK_FIELD);
                Some(self.field.reply())
            }
        }
    }

    /// The text color of a disabled list row.
    pub fn dim_text(&self) -> u32 {
        if self.dark {
            DARK_DIM
        } else {
            gdi::system_color(SysColor::GrayText)
        }
    }
}

/// Applies the theme to a top-level window and every control in it.
pub fn apply(window: Hwnd, dark: bool) {
    theme::set_dark_title(window, dark);
    for child in window.children() {
        apply_control(child, dark);
    }
    window.redraw();
}

fn apply_control(control: Hwnd, dark: bool) {
    let class = control.class().to_ascii_lowercase();
    let pick = |t: ControlTheme| if dark { t } else { ControlTheme::Light };
    match class.as_str() {
        "button" => theme::set_control_theme(control, pick(ControlTheme::DarkExplorer)),
        "edit" | "combobox" | "listbox" => {
            theme::set_control_theme(control, pick(ControlTheme::DarkFields))
        }
        "syslistview32" => {
            theme::set_control_theme(control, pick(ControlTheme::DarkExplorer));
            theme::set_control_theme(controls::header(control), pick(ControlTheme::DarkItems));
            controls::set_table_colors(control, dark.then_some((DARK_FIELD, DARK_TEXT)));
        }
        _ => {}
    }
}
