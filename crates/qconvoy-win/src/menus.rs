//! The menu bar, context menus and the accelerator table from the one
//! keymap table.
//!
//! Each command's menu id is its position in `keymap::commands` plus
//! [`FIRST_ID`]. A menu item reads `label<Tab>keys`, keys in the Windows
//! form. Window-scope keys are accelerators, except Cut, Copy, Paste and
//! Select All, which the focused edit handles itself; table-scope keys act
//! in the table's own key handler.

use qconvoy_app::catalog;
use qconvoy_app::enablement::Enabled;
use qconvoy_app::keymap::{
    self, Command, CommandId, Item, Key, KeyForm, Menu as MenuId, Program, Scope,
};

use crate::icons::{self, Icons};
use crate::sys::Hwnd;
use crate::sys::menu::{self, Menu};
use crate::sys::window::Accel;

/// The menu id of the first command.
pub const FIRST_ID: u16 = 1000;

/// The commands of one program, by menu id.
pub struct Commands {
    program: Program,
    list: Vec<Command>,
}

impl Commands {
    /// The commands of `program`.
    pub fn new(program: Program) -> Commands {
        Commands {
            program,
            list: keymap::commands(program),
        }
    }

    /// The program.
    pub fn program(&self) -> Program {
        self.program
    }

    /// Every command, in menu order.
    pub fn list(&self) -> &[Command] {
        &self.list
    }

    /// The menu id of `id`.
    pub fn menu_id(&self, id: CommandId) -> Option<u16> {
        let at = self.list.iter().position(|c| c.id == id)?;
        u16::try_from(at).ok().and_then(|a| FIRST_ID.checked_add(a))
    }

    /// The command of menu id `menu_id`.
    pub fn command(&self, menu_id: u16) -> Option<CommandId> {
        let at = usize::from(menu_id.checked_sub(FIRST_ID)?);
        self.list.get(at).map(|c| c.id)
    }

    /// The table entry of `id`.
    pub fn entry(&self, id: CommandId) -> Option<&Command> {
        self.list.iter().find(|c| c.id == id)
    }
}

/// The text of a menu item: the label with its mnemonic, then a tab and
/// the keys.
pub fn item_text(c: &Command) -> String {
    match c.keys_for(KeyForm::Windows) {
        Some(k) => format!("{}\t{}", c.label(), k.text(KeyForm::Windows)),
        None => c.label().to_string(),
    }
}

/// True for the commands an edit control runs on its own keys.
pub fn is_clipboard(id: CommandId) -> bool {
    matches!(
        id,
        CommandId::Cut | CommandId::Copy | CommandId::Paste | CommandId::SelectAll
    )
}

/// The virtual key of `key`; `None` for a character without one.
pub fn virtual_key(key: Key) -> Option<u16> {
    Some(match key {
        Key::Char(c) if c.is_ascii_alphanumeric() => u16::from(c.to_ascii_uppercase() as u8),
        Key::Char('=') => 0xBB,
        Key::Char(',') => 0xBC,
        Key::Char('-') => 0xBD,
        Key::Char('.') => 0xBE,
        Key::Char('/') => 0xBF,
        Key::Char(_) => return None,
        Key::F(n) if (1..=12).contains(&n) => 0x70 + u16::from(n - 1),
        Key::F(_) => return None,
        Key::Up => 0x26,
        Key::Down => 0x28,
        Key::Home => 0x24,
        Key::End => 0x23,
        Key::Delete => 0x2E,
        Key::Enter => 0x0D,
    })
}

/// The accelerator keys of `commands`: window scope, clipboard commands
/// left out.
pub fn accelerator_keys(commands: &Commands) -> Vec<menu::Key> {
    commands
        .list()
        .iter()
        .filter(|c| c.scope == Scope::Window && !is_clipboard(c.id))
        .filter_map(|c| {
            let keys = c.keys_for(KeyForm::Windows)?;
            Some(menu::Key {
                vk: virtual_key(keys.key)?,
                ctrl: keys.primary,
                shift: keys.shift,
                alt: keys.alt,
                id: commands.menu_id(c.id)?,
            })
        })
        .collect()
}

/// The accelerator table of `commands`.
pub fn accelerators(commands: &Commands) -> Option<Accel> {
    Accel::new(&accelerator_keys(commands))
}

/// The command a table key runs: `vk` with `mods` held matches a
/// table-scope command's keys.
pub fn table_command(
    commands: &Commands,
    vk: u16,
    ctrl: bool,
    shift: bool,
    alt: bool,
) -> Option<CommandId> {
    commands
        .list()
        .iter()
        .filter(|c| c.scope == Scope::Table)
        .find(|c| {
            c.keys_for(KeyForm::Windows).is_some_and(|k| {
                virtual_key(k.key) == Some(vk)
                    && k.primary == ctrl
                    && k.shift == shift
                    && k.alt == alt
            })
        })
        .map(|c| c.id)
}

fn checked_of(states: &[(CommandId, Enabled, Option<bool>)], id: CommandId) -> Option<bool> {
    states.iter().find(|s| s.0 == id).and_then(|s| s.2)
}

fn enabled_of(states: &[(CommandId, Enabled, Option<bool>)], id: CommandId) -> bool {
    states
        .iter()
        .find(|s| s.0 == id)
        .is_none_or(|s| s.1.is_ok())
}

fn initial_check(c: &Command) -> Option<bool> {
    (c.item != Item::Plain).then_some(false)
}

/// Builds the menu bar of `commands` on `window`, with icons from `icons`.
pub fn build_bar(window: Hwnd, commands: &Commands, icons: &Icons) {
    let bar = Menu::bar();
    let mut theme: Option<Menu> = None;
    for top in [MenuId::File, MenuId::Edit, MenuId::View, MenuId::Help] {
        let popup = Menu::popup();
        let mut group = None;
        for c in commands
            .list()
            .iter()
            .filter(|c| c.menu == top || (top == MenuId::View && c.menu == MenuId::Theme))
        {
            if c.menu == MenuId::Theme {
                let sub = theme.get_or_insert_with(Menu::popup);
                add_item(sub, commands, c, icons);
                continue;
            }
            if let Some(t) = theme.take() {
                popup.add_sub(catalog::menu(MenuId::Theme), t);
                group = Some(u8::MAX);
            }
            if group.is_some_and(|g| g != c.group) {
                popup.separator();
            }
            group = Some(c.group);
            add_item(&popup, commands, c, icons);
        }
        if let Some(t) = theme.take() {
            popup.add_sub(catalog::menu(MenuId::Theme), t);
        }
        bar.add_sub(catalog::menu(top), popup);
    }
    bar.attach(window);
}

fn add_item(menu: &Menu, commands: &Commands, c: &Command, icons: &Icons) {
    let Some(id) = commands.menu_id(c.id) else {
        return;
    };
    let icon = icons::for_command(c.id, initial_check(c));
    icons.with_menu(icon, false, |b| {
        menu.add(id, &item_text(c), b, c.item == Item::Radio)
    });
}

/// A context menu of `ids`, enabled and inked from `states`. Its icons come
/// from the pixels `icons` holds; an icon the cache lacks is left off, since
/// the menu opens on the UI thread.
pub fn context(
    commands: &Commands,
    ids: &[CommandId],
    states: &[(CommandId, Enabled, Option<bool>)],
    icons: &Icons,
) -> Menu {
    let popup = Menu::popup();
    for id in ids {
        let (Some(c), Some(menu_id)) = (commands.entry(*id), commands.menu_id(*id)) else {
            continue;
        };
        let on = enabled_of(states, *id);
        let checked = checked_of(states, *id);
        icons.with_held_menu(icons::for_command(*id, checked), !on, |b| {
            popup.add(menu_id, &item_text(c), b, c.item == Item::Radio);
        });
        popup.set_state(menu_id, on, checked);
    }
    popup
}

/// Renders `states` on `window`'s menu bar: enabled, checked, and with
/// `icons` each item's icon for its state; with `None` each item keeps its
/// icon.
pub fn render(
    window: Hwnd,
    commands: &Commands,
    states: &[(CommandId, Enabled, Option<bool>)],
    icons: Option<&Icons>,
) {
    let Some(bar) = Menu::of(window) else { return };
    let mut menus = Vec::new();
    for pos in 0..4 {
        if let Some(m) = bar.sub(pos) {
            if let Some(theme) = m
                .items()
                .iter()
                .position(|i| i.submenu)
                .and_then(|p| m.sub(u32::try_from(p).ok()?))
            {
                menus.push(theme);
            }
            menus.push(m);
        }
    }
    for (id, enabled, checked) in states {
        let Some(menu_id) = commands.menu_id(*id) else {
            continue;
        };
        let icon = icons::for_command(*id, *checked);
        for m in &menus {
            m.set_state(menu_id, enabled.is_ok(), *checked);
            if let Some(icons) = icons {
                icons.with_menu(icon, enabled.is_err(), |b| m.set_bitmap(menu_id, b));
            }
        }
    }
    Menu::redraw_bar(window);
}
