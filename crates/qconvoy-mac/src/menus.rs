//! The menu bar, the row context menus and key equivalents, from the
//! keymap.
//!
//! The application menu holds About, Preferences (Receive), the Hide items
//! and Quit, as macOS places them, with About, Hide and Quit naming the
//! program's display name; the rest follows the keymap's File,
//! Edit, View and Help menus without About and Quit. A command item carries
//! its icon, its window-scope keys as a key equivalent and the tag
//! [`tag`]; check and radio items show their state through the checked and
//! unchecked icons. Cut, Copy, Paste and Select All send AppKit's standard
//! actions to the first responder, so a text field or the table runs them.
//! Table-scope keys (Delete, the moves) have no key equivalent, since
//! AppKit matches a menu's keys before the focused field sees them; the
//! table matches them ([`table_command`]).

use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSControlStateValueOff, NSControlStateValueOn, NSEventModifierFlags, NSMenu, NSMenuItem,
};
use objc2_foundation::NSString;
use qconvoy_app::catalog;
use qconvoy_app::enablement::Enabled;
use qconvoy_app::keymap::{
    self, Command, CommandId, Item, Key, KeyForm, Keys, Menu, Program, Scope, display,
};

use crate::icons::{self, Icon};
use crate::sys::{self, KeyPress, Target, mtm};

/// The tag of Preferences in the application menu.
pub const SETTINGS: isize = 1;
const TAG_BASE: isize = 1000;

/// The tag of command `index` in `keymap::commands`.
pub fn tag(index: usize) -> isize {
    TAG_BASE.saturating_add(isize::try_from(index).unwrap_or(0))
}

/// The index of `id` in `program`'s keymap.
pub fn command_index(program: Program, id: CommandId) -> Option<usize> {
    keymap::commands(program).iter().position(|c| c.id == id)
}

/// The command of `tag` in `program`'s keymap.
pub fn command_of(program: Program, tag: isize) -> Option<CommandId> {
    let index = usize::try_from(tag.checked_sub(TAG_BASE)?).ok()?;
    keymap::commands(program).get(index).map(|c| c.id)
}

/// AppKit's key equivalent and modifier mask of `keys`.
pub fn key_equivalent(keys: Keys) -> (String, NSEventModifierFlags) {
    let key = match keys.key {
        Key::Char(c) => c.to_string(),
        Key::F(n) => char::from_u32(0xF704 + u32::from(n.saturating_sub(1)))
            .map(String::from)
            .unwrap_or_default(),
        Key::Up => "\u{F700}".into(),
        Key::Down => "\u{F701}".into(),
        Key::Home => "\u{F729}".into(),
        Key::End => "\u{F72B}".into(),
        Key::Delete => "\u{F728}".into(),
        Key::Enter => "\r".into(),
    };
    let mut mask = NSEventModifierFlags::empty();
    if keys.primary {
        mask |= NSEventModifierFlags::Command;
    }
    if keys.shift {
        mask |= NSEventModifierFlags::Shift;
    }
    if keys.alt {
        mask |= NSEventModifierFlags::Option;
    }
    (key, mask)
}

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

fn submenu(title: &str) -> (Retained<NSMenuItem>, Retained<NSMenu>) {
    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm()), &ns(title));
    menu.setAutoenablesItems(false);
    let item = NSMenuItem::new(mtm());
    item.setTitle(&ns(title));
    item.setSubmenu(Some(&menu));
    (item, menu)
}

/// The standard action of a command the first responder runs.
fn responder_action(id: CommandId) -> Option<&'static str> {
    match id {
        CommandId::Cut => Some("cut:"),
        CommandId::Copy => Some("copy:"),
        CommandId::Paste => Some("paste:"),
        CommandId::SelectAll => Some("selectAll:"),
        _ => None,
    }
}

/// The item of `c`, the command at `index` of the keymap.
pub fn item(c: &Command, index: usize, target: &Target) -> Retained<NSMenuItem> {
    let title = display(c.label());
    let keys = c
        .keys_for(KeyForm::Mac)
        .filter(|_| c.scope == Scope::Window)
        .map(key_equivalent);
    let item = match responder_action(c.id) {
        Some(action) => {
            let key = keys.as_ref().map(|(k, _)| k.as_str()).unwrap_or("");
            let i = sys::responder_item(&title, action, key);
            i.setTag(tag(index));
            i
        }
        None => {
            let i = NSMenuItem::new(mtm());
            i.setTitle(&ns(&title));
            sys::bind_item(&i, target, tag(index));
            if let Some((key, _)) = &keys {
                i.setKeyEquivalent(&ns(key));
            }
            i
        }
    };
    if let Some((_, mask)) = keys {
        item.setKeyEquivalentModifierMask(mask);
    }
    match c.item {
        Item::Plain => item.setImage(icons::ui(icons::for_command(c.id)).as_deref()),
        Item::Check | Item::Radio => sys::state_images(
            &item,
            icons::ui(Icon::Checked).as_deref(),
            icons::ui(Icon::Unchecked).as_deref(),
        ),
    }
    item
}

/// The commands the application menu takes from the keymap's menus.
fn in_app_menu(id: CommandId) -> bool {
    matches!(id, CommandId::About | CommandId::Quit)
}

/// The menu bar of `program` and its command items with their commands;
/// `target` receives every item's tag.
pub fn menubar(
    program: Program,
    target: &Target,
) -> (Retained<NSMenu>, Vec<(CommandId, Retained<NSMenuItem>)>) {
    let bar = NSMenu::initWithTitle(NSMenu::alloc(mtm()), &ns(""));
    let commands = keymap::commands(program);
    let mut items = Vec::new();
    let find = |id: CommandId| commands.iter().position(|c| c.id == id);

    let name = crate::frame::title(program);
    let (app_item, app_menu) = submenu(name);
    bar.addItem(&app_item);
    if let Some(i) = find(CommandId::About) {
        let about = item(&commands[i], i, target);
        about.setTitle(&ns(&catalog::about_app(name)));
        app_menu.addItem(&about);
        items.push((CommandId::About, about));
    }
    app_menu.addItem(&NSMenuItem::separatorItem(mtm()));
    if !crate::settings::commands(program).is_empty() {
        let prefs = NSMenuItem::new(mtm());
        prefs.setTitle(&ns(catalog::PREFERENCES_MENU));
        sys::bind_item(&prefs, target, SETTINGS);
        prefs.setKeyEquivalent(&ns(","));
        prefs.setImage(icons::ui(Icon::Preferences).as_deref());
        app_menu.addItem(&prefs);
        app_menu.addItem(&NSMenuItem::separatorItem(mtm()));
    }
    for (title, action, key, mask) in [
        (
            catalog::hide_app(name),
            "hide:",
            "h",
            NSEventModifierFlags::Command,
        ),
        (
            catalog::HIDE_OTHERS.to_string(),
            "hideOtherApplications:",
            "h",
            NSEventModifierFlags::Command | NSEventModifierFlags::Option,
        ),
        (
            catalog::SHOW_ALL.to_string(),
            "unhideAllApplications:",
            "",
            NSEventModifierFlags::empty(),
        ),
    ] {
        let i = sys::responder_item(&title, action, key);
        i.setKeyEquivalentModifierMask(mask);
        app_menu.addItem(&i);
    }
    app_menu.addItem(&NSMenuItem::separatorItem(mtm()));
    if let Some(i) = find(CommandId::Quit) {
        let quit = item(&commands[i], i, target);
        quit.setTitle(&ns(&catalog::quit_app(name)));
        app_menu.addItem(&quit);
        items.push((CommandId::Quit, quit));
    }

    let mut current: Option<(Menu, Retained<NSMenu>, u8)> = None;
    let mut theme: Option<Retained<NSMenu>> = None;
    for (index, c) in commands.iter().enumerate() {
        if in_app_menu(c.id) {
            continue;
        }
        let top = if c.menu == Menu::Theme {
            Menu::View
        } else {
            c.menu
        };
        let fresh = current.as_ref().is_none_or(|(m, _, _)| *m != top);
        if fresh {
            let (it, menu) = submenu(&display(keymap::menu_label(top)));
            bar.addItem(&it);
            current = Some((top, menu, c.group));
        }
        let Some((_, menu, group)) = current.as_mut() else {
            continue;
        };
        if !fresh && *group != c.group {
            menu.addItem(&NSMenuItem::separatorItem(mtm()));
            *group = c.group;
        }
        let it = item(c, index, target);
        if c.menu == Menu::Theme {
            let sub = theme.get_or_insert_with(|| {
                let (ti, tm) = submenu(&display(keymap::menu_label(Menu::Theme)));
                menu.addItem(&ti);
                tm
            });
            sub.addItem(&it);
        } else {
            menu.addItem(&it);
        }
        items.push((c.id, it));
    }
    (bar, items)
}

/// A context menu of `ids`, each item tagged as in the menu bar.
pub fn context(
    program: Program,
    ids: &[CommandId],
    target: &Target,
) -> (Retained<NSMenu>, Vec<(CommandId, Retained<NSMenuItem>)>) {
    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm()), &ns(""));
    menu.setAutoenablesItems(false);
    let commands = keymap::commands(program);
    let mut items = Vec::new();
    for id in ids {
        if let Some(index) = commands.iter().position(|c| c.id == *id) {
            let it = item(&commands[index], index, target);
            menu.addItem(&it);
            items.push((*id, it));
        }
    }
    (menu, items)
}

/// The Delete key (backspace) and forward delete.
const DELETE: [char; 2] = ['\u{7f}', '\u{F728}'];

/// The table-scope command of `program` whose macOS keys `k` presses:
/// Delete matches either delete key.
pub fn table_command(program: Program, k: KeyPress) -> Option<CommandId> {
    keymap::commands(program)
        .iter()
        .filter(|c| c.scope == Scope::Table)
        .find(|c| {
            c.keys_for(KeyForm::Mac).is_some_and(|keys| {
                let (key, mask) = key_equivalent(keys);
                let hit = match keys.key {
                    Key::Delete => DELETE.contains(&k.key),
                    _ => key.starts_with(k.key),
                };
                hit && !k.control
                    && k.command == mask.contains(NSEventModifierFlags::Command)
                    && k.shift == mask.contains(NSEventModifierFlags::Shift)
                    && k.option == mask.contains(NSEventModifierFlags::Option)
            })
        })
        .map(|c| c.id)
}

/// Renders the enabled and check states of `states` on `items`.
pub fn render(
    items: &[(CommandId, Retained<NSMenuItem>)],
    states: &[(CommandId, Enabled, Option<bool>)],
) {
    for (id, enabled, check) in states {
        for (_, it) in items.iter().filter(|(i, _)| i == id) {
            it.setEnabled(enabled.is_ok());
            if let Some(on) = check {
                it.setState(if *on {
                    NSControlStateValueOn
                } else {
                    NSControlStateValueOff
                });
            }
        }
    }
}
