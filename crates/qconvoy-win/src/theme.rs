//! View > Theme on Win32: Light, Dark, and System, which follows Windows'
//! app mode. A switch restyles the open windows in place, so no window is
//! rebuilt.
//!
//! Dark sets the dark title bar through `DwmSetWindowAttribute` with a
//! frame redraw, the system's dark control themes where Windows has one
//! (`DarkMode_Explorer` for buttons, lists, multi-line edits and tooltips,
//! `DarkMode_CFD` for single-line edits and combo boxes,
//! `DarkMode_ItemsView` for list headers) with each control's dark-mode
//! allowance for its scroll bars, list view colors, the window, label and field colors through
//! `WM_CTLCOLOR*`, the header text through its custom draw and a painted
//! tab strip, and `sys::menubar`'s menu bar and pop-up menu side. Light
//! sets every control's default theme again, which also clears a dark theme
//! left from a dark start. Check box text keeps the light look.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use qconvoy_app::ink::Ink;
use qconvoy_app::parts;
use qconvoy_app::prefs::Theme;

use crate::icons::Icons;
use crate::sys::dark::{self, TabColors};
use crate::sys::gdi::{self, Brush, SysColor};
use crate::sys::menubar::{self, BarColors};
use crate::sys::theme::{self, ControlTheme};
use crate::sys::window::{ColorKind, Dc};
use crate::sys::{Hwnd, buttons, controls, cue, edits, query};

const DARK_BG: u32 = 0x0020_2020;
const DARK_FIELD: u32 = 0x002b_2b2b;
const DARK_TEXT: u32 = 0x00e6_e6e6;
/// Dim text of menus and lists, and the cue text of an empty field: 5.4:1 on `DARK_FIELD`.
const DARK_DIM: u32 = 0x00a0_a0a0;
/// The cue text of an empty field under Light, the gray the edit draws its
/// own cue in: 7.2:1 on white, 6.3:1 on `COLOR_BTNFACE`.
const LIGHT_CUE: u32 = 0x0057_5757;
const DARK_LINE: u32 = 0x0055_5555;
/// A disabled push button's text under Dark.
const DARK_DISABLED: u32 = 0x0080_8080;

static DARK_TABS: TabColors = TabColors {
    back: DARK_BG,
    tab: DARK_BG,
    selected: DARK_FIELD,
    text: DARK_TEXT,
    line: DARK_LINE,
};

static DARK_BAR: BarColors = BarColors {
    back: DARK_BG,
    hot: 0x0035_3535,
    selected: 0x0040_4040,
    text: DARK_TEXT,
    dim: DARK_DIM,
};

thread_local!(static SIMULATED: Cell<Option<bool>> = const { Cell::new(None) });
thread_local!(static CONTRAST: Cell<Option<bool>> = const { Cell::new(None) });

/// True when `theme` draws dark; System reads `system_dark`, the app mode.
pub fn is_dark(theme: Theme, system_dark: bool) -> bool {
    match theme {
        Theme::Light => false,
        Theme::Dark => true,
        Theme::System => system_dark,
    }
}

/// Windows' app mode now, true for dark; the simulated mode while one is
/// set on this thread.
pub fn system_dark() -> bool {
    SIMULATED.with(Cell::get).unwrap_or_else(theme::apps_dark)
}

/// Sets the app mode [`system_dark`] reports on this thread in place of
/// Windows'; `None` reads Windows' again.
pub fn simulate_system(dark: Option<bool>) {
    SIMULATED.with(|s| s.set(dark));
}

/// Whether a Windows contrast theme is on; the simulated answer while one is
/// set on this thread.
fn contrast_theme() -> bool {
    CONTRAST
        .with(Cell::get)
        .unwrap_or_else(theme::contrast_theme)
}

/// Sets whether a contrast theme is reported on this thread in place of
/// Windows' answer; `None` reads Windows' again.
pub fn simulate_contrast(on: Option<bool>) {
    CONTRAST.with(|c| c.set(on));
}

/// `ink` as GDI takes a color, `0x00BBGGRR`.
fn gdi_ink(ink: Ink, dark: bool) -> u32 {
    ink.rgb(dark, false).swap_bytes() >> 8
}

thread_local!(static MENUS_DARK: Cell<bool> = const { Cell::new(false) });

/// Sets the side pop-up menus draw on and clears uxtheme's cached menu
/// theme, so menus opened from now on take `dark`; where Windows lacks the
/// calls, menus stay light.
pub fn menus_follow(dark: bool) {
    thread_local!(static BUILD: u32 = theme::os_version()
        .rsplit('.')
        .next()
        .and_then(|b| b.parse().ok())
        .unwrap_or(0));
    let set = menubar::set_menu_side(dark, BUILD.with(|b| *b));
    MENUS_DARK.with(|m| m.set(dark && set));
}

/// True while pop-up menus draw dark, so their icons take the dark ink.
pub fn menus_dark() -> bool {
    MENUS_DARK.with(Cell::get)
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

    /// The `WM_CTLCOLOR*` reply; `None` keeps the light default. A hint draws
    /// as ordinary text while a Windows contrast theme is on.
    pub fn color(&self, dc: Dc, kind: ColorKind) -> Option<isize> {
        let hint = kind == ColorKind::Hint && !contrast_theme();
        if !self.dark {
            return match kind {
                ColorKind::Static | ColorKind::Hint | ColorKind::Button | ColorKind::Link => {
                    let text = if kind == ColorKind::Link {
                        gdi::system_color(SysColor::HotLight)
                    } else if hint {
                        gdi_ink(Ink::Hint, false)
                    } else {
                        gdi::system_color(SysColor::Text)
                    };
                    gdi::set_colors(dc, text, gdi::system_color(SysColor::Face));
                    Some(self.background.reply())
                }
                ColorKind::Edit | ColorKind::List => None,
            };
        }
        match kind {
            ColorKind::Static | ColorKind::Hint | ColorKind::Button => {
                let text = if hint {
                    gdi_ink(Ink::Hint, true)
                } else {
                    DARK_TEXT
                };
                gdi::set_colors(dc, text, DARK_BG);
                Some(self.background.reply())
            }
            ColorKind::Link => {
                gdi::set_colors(dc, gdi_ink(Ink::Link, true), DARK_BG);
                Some(self.background.reply())
            }
            ColorKind::Edit | ColorKind::List => {
                gdi::set_colors(dc, DARK_TEXT, DARK_FIELD);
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

/// The palette and UI icons a program window and its dialogs draw with.
/// A switch replaces both; an open dialog reads them at its next paint or
/// menu.
#[derive(Clone)]
pub struct Current(Rc<RefCell<(Rc<Palette>, Rc<Icons>)>>);

impl Current {
    /// Starts with `palette` and `icons`.
    pub fn new(palette: Palette, icons: Icons) -> Current {
        Current(Rc::new(RefCell::new((Rc::new(palette), Rc::new(icons)))))
    }

    /// The palette in use.
    pub fn palette(&self) -> Rc<Palette> {
        Rc::clone(&self.0.borrow().0)
    }

    /// The UI icons in use.
    pub fn icons(&self) -> Rc<Icons> {
        Rc::clone(&self.0.borrow().1)
    }

    /// True while the dark palette is in use.
    pub fn dark(&self) -> bool {
        self.0.borrow().0.dark()
    }

    /// Puts `palette` and `icons` in use and returns the old pair, which
    /// the caller drops once every menu item and button holds the new icons.
    pub fn replace(&self, palette: Palette, icons: Icons) -> (Rc<Palette>, Rc<Icons>) {
        std::mem::replace(
            &mut *self.0.borrow_mut(),
            (Rc::new(palette), Rc::new(icons)),
        )
    }
}

/// Applies the theme to a top-level window, every control in it and its
/// tooltips, then repaints it.
pub fn apply(window: Hwnd, dark: bool) {
    menubar::set_bar_colors(window, dark.then_some(&DARK_BAR));
    parts::mark("theme-bar");
    theme::set_dark_title(window, dark);
    parts::mark("theme-title");
    buttons::set_disabled_text(window, dark.then_some(DARK_DISABLED));
    for child in window.children() {
        apply_control(child, dark);
    }
    parts::mark("theme-controls");
    for tip in dark::owned_tooltips(window) {
        theme::set_control_theme(tip, pick(dark, ControlTheme::DarkExplorer));
    }
    parts::mark("theme-tips");
    window.redraw();
    parts::mark("theme-redraw");
}

fn pick(dark: bool, t: ControlTheme) -> ControlTheme {
    if dark { t } else { ControlTheme::Light }
}

fn apply_control(control: Hwnd, dark: bool) {
    let class = control.class().to_ascii_lowercase();
    match class.as_str() {
        "button" => theme::set_control_theme(control, pick(dark, ControlTheme::DarkExplorer)),
        // A multi-line edit and a list box scroll, and `DarkMode_CFD` has
        // no dark scroll bar. An edit's margins return to 0 after
        // `WM_THEMECHANGED`, as after `WM_SETFONT`.
        "edit" if query::multiline(control) => {
            dark::set_edit_border(control, dark.then_some(DARK_LINE));
            theme::set_control_theme(control, pick(dark, ControlTheme::DarkExplorer));
            edits::zero_margins(control);
        }
        "listbox" => theme::set_control_theme(control, pick(dark, ControlTheme::DarkExplorer)),
        "edit" => {
            theme::set_control_theme(control, pick(dark, ControlTheme::DarkFields));
            cue::set_cue_color(control, if dark { DARK_DIM } else { LIGHT_CUE });
            edits::zero_margins(control);
        }
        "combobox" => {
            theme::set_control_theme(control, pick(dark, ControlTheme::DarkFields));
            let list = dark::combo_list(control);
            if !list.is_none() {
                theme::set_control_theme(list, pick(dark, ControlTheme::DarkExplorer));
            }
        }
        // `DarkMode_Explorer` gives the rows dark scroll bars and draws column
        // separators in them; `DarkMode_ItemsView` draws no separators and
        // leaves the scroll bars light (measured on the Windows runners).
        "syslistview32" => {
            theme::set_control_theme(control, pick(dark, ControlTheme::DarkExplorer));
            theme::set_control_theme(
                controls::header(control),
                pick(dark, ControlTheme::DarkItems),
            );
            controls::set_table_colors(control, dark.then_some((DARK_FIELD, DARK_TEXT)));
            dark::set_header_text(control, dark.then_some(DARK_TEXT));
        }
        "systabcontrol32" => dark::set_tab_colors(control, dark.then_some(&DARK_TABS)),
        _ => {}
    }
}
