//! Icons: the `assets/icons/ui/` SVGs on menu items and buttons, inked for
//! the theme, and the program icons for windows and About.
//!
//! The SVGs are compiled in. A UI icon draws in `currentColor`, replaced by
//! the theme's ink, and is rendered at the system's small icon size for the
//! window's DPI. A disabled menu item shows its icon faded. Check and radio
//! items show the checked or unchecked icon for their state.

use std::cell::RefCell;
use std::collections::HashMap;

use qconvoy_app::keymap::{CommandId, Program};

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

/// Rendered UI icons for one window, by theme and DPI. Menus and buttons
/// hold the handles, so a set lives as long as its window. Menu icons take
/// the ink of the menus' own side, which stays light where Windows cannot
/// draw dark menus.
#[derive(Default)]
pub struct Icons {
    dark: bool,
    menu_dark: bool,
    side: i32,
    menu: RefCell<HashMap<(Icon, bool), Bitmap>>,
    buttons: RefCell<HashMap<(Icon, bool), HIcon>>,
}

impl Icons {
    /// An empty set for the theme, the menus' side and the small icon size
    /// at `dpi`.
    pub fn new(dark: bool, menu_dark: bool, dpi: u32) -> Icons {
        Icons {
            dark,
            menu_dark,
            side: gdi::small_icon(dpi),
            ..Icons::default()
        }
    }

    /// The theme the set is inked for.
    pub fn dark(&self) -> bool {
        self.dark
    }

    /// Calls `f` with the menu bitmap of `icon`, faded when `disabled`.
    pub fn with_menu<T>(
        &self,
        icon: Icon,
        disabled: bool,
        f: impl FnOnce(Option<&Bitmap>) -> T,
    ) -> T {
        let mut menu = self.menu.borrow_mut();
        if let std::collections::hash_map::Entry::Vacant(slot) = menu.entry((icon, disabled)) {
            let px = pixels(icon, self.menu_dark, self.side)
                .map(|p| if disabled { p.faded(40) } else { p });
            if let Some(b) = px.as_ref().and_then(Bitmap::new) {
                slot.insert(b);
            }
        }
        f(menu.get(&(icon, disabled)))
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
        let mut buttons = self.buttons.borrow_mut();
        let right = if text { self.side / 2 } else { 0 };
        if !buttons.contains_key(&(icon, text))
            && let Some(i) =
                pixels(icon, self.dark, self.side).and_then(|p| HIcon::padded(&p, right))
        {
            buttons.insert((icon, text), i);
        }
        f(buttons.get(&(icon, text)))
    }
}
