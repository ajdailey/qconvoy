//! Icons: the `assets/icons/ui/` SVGs on menu items and buttons, inked for
//! the theme, and the program icons for windows and About.
//!
//! The SVGs are compiled in. A UI icon draws in `currentColor`, replaced by
//! the theme's ink, and is rendered at the system's small icon size for the
//! window's DPI. A disabled menu item shows its icon faded. Check and radio
//! items show the checked or unchecked icon for their state.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use qconvoy_app::keymap::{CommandId, Program};
use qconvoy_app::tasks::CancelToken;

use crate::sys::gdi::{self, Bitmap, Icon as HIcon, Pixels};
use crate::sys::svg;

/// One UI icon.
#[allow(missing_docs, reason = "each variant is its SVG")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    About,
    Add,
    Checked,
    Clear,
    Close,
    Copy,
    Cut,
    Help,
    MoveBottom,
    MoveDown,
    MoveTop,
    MoveUp,
    Open,
    Paste,
    Preferences,
    Quit,
    Reload,
    Remove,
    Reveal,
    Save,
    SelectAll,
    Send,
    Stop,
    Unchecked,
    ZoomIn,
    ZoomOut,
}

impl Icon {
    /// Every UI icon.
    pub const ALL: [Icon; 26] = [
        Icon::About,
        Icon::Add,
        Icon::Checked,
        Icon::Clear,
        Icon::Close,
        Icon::Copy,
        Icon::Cut,
        Icon::Help,
        Icon::MoveBottom,
        Icon::MoveDown,
        Icon::MoveTop,
        Icon::MoveUp,
        Icon::Open,
        Icon::Paste,
        Icon::Preferences,
        Icon::Quit,
        Icon::Reload,
        Icon::Remove,
        Icon::Reveal,
        Icon::Save,
        Icon::SelectAll,
        Icon::Send,
        Icon::Stop,
        Icon::Unchecked,
        Icon::ZoomIn,
        Icon::ZoomOut,
    ];
}

fn svg_text(icon: Icon) -> &'static str {
    match icon {
        Icon::About => include_str!("../../../assets/icons/ui/about.svg"),
        Icon::Add => include_str!("../../../assets/icons/ui/add.svg"),
        Icon::Checked => include_str!("../../../assets/icons/ui/checked.svg"),
        Icon::Clear => include_str!("../../../assets/icons/ui/clear.svg"),
        Icon::Close => include_str!("../../../assets/icons/ui/close.svg"),
        Icon::Copy => include_str!("../../../assets/icons/ui/copy.svg"),
        Icon::Cut => include_str!("../../../assets/icons/ui/cut.svg"),
        Icon::Help => include_str!("../../../assets/icons/ui/help.svg"),
        Icon::MoveBottom => include_str!("../../../assets/icons/ui/move-bottom.svg"),
        Icon::MoveDown => include_str!("../../../assets/icons/ui/move-down.svg"),
        Icon::MoveTop => include_str!("../../../assets/icons/ui/move-top.svg"),
        Icon::MoveUp => include_str!("../../../assets/icons/ui/move-up.svg"),
        Icon::Open => include_str!("../../../assets/icons/ui/open.svg"),
        Icon::Paste => include_str!("../../../assets/icons/ui/paste.svg"),
        Icon::Preferences => include_str!("../../../assets/icons/ui/preferences.svg"),
        Icon::Quit => include_str!("../../../assets/icons/ui/quit.svg"),
        Icon::Reload => include_str!("../../../assets/icons/ui/reload.svg"),
        Icon::Remove => include_str!("../../../assets/icons/ui/remove.svg"),
        Icon::Reveal => include_str!("../../../assets/icons/ui/reveal.svg"),
        Icon::Save => include_str!("../../../assets/icons/ui/save.svg"),
        Icon::SelectAll => include_str!("../../../assets/icons/ui/select-all.svg"),
        Icon::Send => include_str!("../../../assets/icons/ui/send.svg"),
        Icon::Stop => include_str!("../../../assets/icons/ui/stop.svg"),
        Icon::Unchecked => include_str!("../../../assets/icons/ui/unchecked.svg"),
        Icon::ZoomIn => include_str!("../../../assets/icons/ui/zoom-in.svg"),
        Icon::ZoomOut => include_str!("../../../assets/icons/ui/zoom-out.svg"),
    }
}

/// The icon of menu command `id`; `checked` is the state of a check or
/// radio item.
pub fn for_command(id: CommandId, checked: Option<bool>) -> Icon {
    use CommandId as C;
    if let Some(on) = checked {
        return if on { Icon::Checked } else { Icon::Unchecked };
    }
    match id {
        C::AddFiles | C::AddFolder | C::QueueText | C::GenerateKey => Icon::Add,
        C::Send => Icon::Send,
        C::Receive | C::TestConnection | C::CheckForUpdates => Icon::Reload,
        C::Cancel | C::Stop => Icon::Stop,
        C::ShowKey | C::EnterKey | C::OpenSettingsFolder | C::OpenLogFolder => Icon::Open,
        C::SaveProfile
        | C::SaveProfileAs
        | C::ExportKey
        | C::ExportProfile
        | C::ExportCliConfig => Icon::Save,
        C::ImportProfile => Icon::Open,
        C::RenameProfile | C::ManageProfiles | C::CommandPalette => Icon::Preferences,
        C::DeleteProfile | C::RemoveSelected | C::RemoveFromLog => Icon::Remove,
        C::DeleteRows => Icon::Clear,
        C::Quit => Icon::Quit,
        C::Cut => Icon::Cut,
        C::Copy | C::CopyDetails | C::CopyPath => Icon::Copy,
        C::Paste => Icon::Paste,
        C::SelectAll => Icon::SelectAll,
        C::MoveUp => Icon::MoveUp,
        C::MoveDown => Icon::MoveDown,
        C::MoveToTop => Icon::MoveTop,
        C::MoveToBottom => Icon::MoveBottom,
        C::ShowInFolder => Icon::Reveal,
        C::ZoomIn => Icon::ZoomIn,
        C::ZoomOut => Icon::ZoomOut,
        C::ZoomReset => Icon::Reload,
        C::UserGuide
        | C::KeyboardShortcuts
        | C::CommandLineOptions
        | C::ShowLog
        | C::ReportIssue => Icon::Help,
        C::About => Icon::About,
        C::ThemeLight | C::ThemeDark | C::ThemeSystem | C::DebugLogFile | C::ReceiveAtStartup => {
            Icon::Unchecked
        }
    }
}

/// The ink of UI icons on a light or a dark theme.
pub fn ink(dark: bool) -> &'static str {
    if dark { "#e6e6e6" } else { "#303030" }
}

/// `icon` rendered at `side` px in the theme's ink.
pub fn pixels(icon: Icon, dark: bool, side: i32) -> Option<Pixels> {
    let text = svg_text(icon).replace("currentColor", ink(dark));
    svg::render(&text, 16.0, side)
        .map_err(|e| log::warn!("icon {icon:?} not rendered: {e}"))
        .ok()
}

/// The program icon of `program`; the light variant for a light theme.
pub fn app_pixels(program: Program, light: bool, side: i32) -> Option<Pixels> {
    let text = match (program, light) {
        (Program::Send, false) => include_str!("../../../assets/icons/app/qconvoy.svg"),
        (Program::Send, true) => include_str!("../../../assets/icons/app/qconvoy-light.svg"),
        (Program::Receive, false) => include_str!("../../../assets/icons/app/qconvoy-receive.svg"),
        (Program::Receive, true) => {
            include_str!("../../../assets/icons/app/qconvoy-receive-light.svg")
        }
    };
    svg::render(text, 256.0, side)
        .map_err(|e| log::warn!("program icon not rendered: {e}"))
        .ok()
}

/// The program icon as a window icon at `side` px.
pub fn app_icon(program: Program, light: bool, side: i32) -> Option<HIcon> {
    app_pixels(program, light, side).and_then(|p| HIcon::new(&p))
}

/// A window's rendered UI icons at one size, in both inks. Each icon is
/// rendered from its SVG once per ink; its menu bitmaps and button icons are
/// made from those pixels on first use and kept, so a theme switch after the
/// first reuses them. Menus and buttons hold the handles, so the cache lives
/// as long as its window, or until a DPI change replaces it and every item
/// holds the new handles.
struct Cache {
    generation: u64,
    side: i32,
    /// Icons rendered on the UI thread.
    ui_renders: Cell<usize>,
    pixels: RefCell<HashMap<(Icon, bool), Option<Pixels>>>,
    menu: RefCell<HashMap<(Icon, bool, bool), Bitmap>>,
    buttons: RefCell<HashMap<(Icon, bool, bool), HIcon>>,
}

impl Cache {
    /// `f` of the pixels of `icon` in the dark or the light ink, rendered
    /// here when `render` is set and the cache lacks them; `None` when the
    /// icon did not render, which is not retried, or is not held.
    fn with_pixels<T>(
        &self,
        icon: Icon,
        dark: bool,
        render: bool,
        f: impl FnOnce(&Pixels) -> T,
    ) -> Option<T> {
        let key = (icon, dark);
        let mut held = self.pixels.borrow_mut();
        if render && !held.contains_key(&key) {
            self.ui_renders.set(self.ui_renders.get().saturating_add(1));
            held.insert(key, pixels(icon, dark, self.side));
        }
        held.get(&key)?.as_ref().map(f)
    }
}

thread_local!(static GENERATION: Cell<u64> = const { Cell::new(0) });

/// Icons a worker renders for one cache.
pub struct Render {
    generation: u64,
    side: i32,
    icons: Vec<(Icon, bool)>,
}

impl Render {
    /// Renders every icon, checking `token` before each; `None` once it is
    /// canceled.
    pub fn run(self, token: &CancelToken) -> Option<Rendered> {
        svg::on_worker(|| {
            let mut out = Vec::with_capacity(self.icons.len());
            for (icon, dark) in self.icons {
                if token.is_canceled() {
                    return None;
                }
                out.push(((icon, dark), pixels(icon, dark, self.side)));
            }
            Some(Rendered {
                generation: self.generation,
                pixels: out,
            })
        })
    }
}

/// A worker's render, for [`Icons::fill`].
pub struct Rendered {
    generation: u64,
    pixels: Vec<((Icon, bool), Option<Pixels>)>,
}

/// The UI icons of one theme, from a window's cache of both inks. Menu
/// icons take the ink of the menus' own side, which stays light where
/// Windows cannot draw dark menus.
pub struct Icons {
    dark: bool,
    menu_dark: bool,
    cache: Rc<Cache>,
}

impl Icons {
    /// The icons of the theme and the menus' side at the small icon size
    /// for `dpi`, in a new, empty cache.
    pub fn new(dark: bool, menu_dark: bool, dpi: u32) -> Icons {
        Icons {
            dark,
            menu_dark,
            cache: Rc::new(Cache {
                generation: GENERATION.with(|g| {
                    g.set(g.get().wrapping_add(1));
                    g.get()
                }),
                side: gdi::small_icon(dpi),
                ui_renders: Cell::new(0),
                pixels: RefCell::default(),
                menu: RefCell::default(),
                buttons: RefCell::default(),
            }),
        }
    }

    /// The icons of a theme from this cache, or from a new one when `dpi`
    /// gives another icon size.
    pub fn follow(&self, dark: bool, menu_dark: bool, dpi: u32) -> Icons {
        if gdi::small_icon(dpi) != self.cache.side {
            return Icons::new(dark, menu_dark, dpi);
        }
        Icons {
            dark,
            menu_dark,
            cache: Rc::clone(&self.cache),
        }
    }

    /// The theme the icons are inked for.
    pub fn dark(&self) -> bool {
        self.dark
    }

    /// The icons of both inks the cache has not rendered, for a worker;
    /// `None` when it holds them all.
    pub fn render(&self) -> Option<Render> {
        let pixels = self.cache.pixels.borrow();
        let icons: Vec<(Icon, bool)> = Icon::ALL
            .iter()
            .flat_map(|i| [(*i, false), (*i, true)])
            .filter(|k| !pixels.contains_key(k))
            .collect();
        (!icons.is_empty()).then(|| Render {
            generation: self.cache.generation,
            side: self.cache.side,
            icons,
        })
    }

    /// True when the cache holds the pixels of every icon in the theme's
    /// ink and the menus' ink, so applying the icons renders none.
    pub fn ready(&self) -> bool {
        let pixels = self.cache.pixels.borrow();
        Icon::ALL.iter().all(|i| {
            pixels.contains_key(&(*i, self.dark)) && pixels.contains_key(&(*i, self.menu_dark))
        })
    }

    /// Puts a worker's pixels into the cache where it has none; a render
    /// made for a replaced cache is dropped.
    pub fn fill(&self, rendered: Rendered) {
        if rendered.generation != self.cache.generation {
            return;
        }
        let mut pixels = self.cache.pixels.borrow_mut();
        for (key, px) in rendered.pixels {
            pixels.entry(key).or_insert(px);
        }
    }

    /// The icons the cache has rendered on the UI thread.
    pub fn ui_renders(&self) -> usize {
        self.cache.ui_renders.get()
    }

    /// The icon side in pixels.
    pub fn side(&self) -> i32 {
        self.cache.side
    }

    /// The pixel bytes the cache holds: its rendered pixels, menu bitmaps,
    /// and button icons with their one-bit masks.
    pub fn bytes(&self) -> usize {
        let c = &self.cache;
        let side = usize::try_from(c.side).unwrap_or(0);
        let square = side.saturating_mul(side).saturating_mul(4);
        let pixels = c.pixels.borrow().values().flatten().count();
        let menu = c.menu.borrow().len();
        let buttons: usize = c
            .buttons
            .borrow()
            .keys()
            .map(|&(_, _, text)| {
                let w = if text {
                    side.saturating_mul(3) / 2
                } else {
                    side
                };
                w.saturating_mul(side).saturating_mul(33) / 8
            })
            .sum();
        square
            .saturating_mul(pixels.saturating_add(menu))
            .saturating_add(buttons)
    }

    /// Calls `f` with the menu bitmap of `icon`, faded when `disabled`.
    pub fn with_menu<T>(
        &self,
        icon: Icon,
        disabled: bool,
        f: impl FnOnce(Option<&Bitmap>) -> T,
    ) -> T {
        self.menu_bitmap(icon, disabled, true, f)
    }

    /// [`Self::with_menu`] from the pixels the cache holds: `None` for an
    /// icon it lacks, which is not rendered.
    pub fn with_held_menu<T>(
        &self,
        icon: Icon,
        disabled: bool,
        f: impl FnOnce(Option<&Bitmap>) -> T,
    ) -> T {
        self.menu_bitmap(icon, disabled, false, f)
    }

    fn menu_bitmap<T>(
        &self,
        icon: Icon,
        disabled: bool,
        render: bool,
        f: impl FnOnce(Option<&Bitmap>) -> T,
    ) -> T {
        let key = (icon, self.menu_dark, disabled);
        let mut menu = self.cache.menu.borrow_mut();
        if !menu.contains_key(&key)
            && let Some(b) = self
                .cache
                .with_pixels(icon, self.menu_dark, render, |p| {
                    if disabled {
                        Bitmap::new(&p.faded(40))
                    } else {
                        Bitmap::new(p)
                    }
                })
                .flatten()
        {
            menu.insert(key, b);
        }
        f(menu.get(&key))
    }

    /// Calls `f` with the icon of `icon` for a button with text: half the
    /// icon's side of transparent space after it keeps the text off it.
    pub fn with_button<T>(&self, icon: Icon, f: impl FnOnce(Option<&HIcon>) -> T) -> T {
        self.button_icon(icon, true, f)
    }

    /// Calls `f` with the icon of `icon` for an icon-only button.
    pub fn with_icon_only<T>(&self, icon: Icon, f: impl FnOnce(Option<&HIcon>) -> T) -> T {
        self.button_icon(icon, false, f)
    }

    fn button_icon<T>(&self, icon: Icon, text: bool, f: impl FnOnce(Option<&HIcon>) -> T) -> T {
        let key = (icon, self.dark, text);
        let right = if text { self.cache.side / 2 } else { 0 };
        let mut buttons = self.cache.buttons.borrow_mut();
        if !buttons.contains_key(&key)
            && let Some(i) = self
                .cache
                .with_pixels(icon, self.dark, true, |p| HIcon::padded(p, right))
                .flatten()
        {
            buttons.insert(key, i);
        }
        f(buttons.get(&key))
    }
}
