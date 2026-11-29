//! The menu bar, its actions and accelerators, from the one keymap table.
//!
//! Each command is the window action `win.<name>`: `add-files` for
//! `AddFiles`. View > Theme is one stateful action `win.theme` whose target
//! is `light`, `dark` or `system`; Debug Log File is a stateful boolean.
//! A window-scope key becomes an application accelerator. Cut, Copy, Paste
//! and Select All stay with the focused text field, and a `Scope::Table` key
//! acts only in the table ([`table_shortcuts`]); their menu items show the
//! keys through the `accel` attribute without binding them, so a text field
//! keeps Delete, Shift+Delete and Ctrl+C.

use std::collections::BTreeMap;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{gio, glib};
use qconvoy_app::catalog;
use qconvoy_app::enablement::Enabled;
use qconvoy_app::keymap::{self, Command, CommandId, Item, Key, Keys, Menu, Program, Scope};

/// The action name of `id`, without the `win.` prefix.
pub fn action_name(id: CommandId) -> String {
    if let Some(theme) = theme_target(id) {
        return format!("theme::{theme}");
    }
    let mut out = String::new();
    for (i, c) in format!("{id:?}").chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            out.push('-');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// The `win.theme` target of a theme command.
pub fn theme_target(id: CommandId) -> Option<&'static str> {
    match id {
        CommandId::ThemeLight => Some("light"),
        CommandId::ThemeDark => Some("dark"),
        CommandId::ThemeSystem => Some("system"),
        _ => None,
    }
}

/// `label` in GTK's mnemonic form: `&x` becomes `_x`, `&&` a literal `&`,
/// and a literal `_` is doubled.
pub fn mnemonic_label(label: &str) -> String {
    let mut out = String::with_capacity(label.len().saturating_add(1));
    let mut chars = label.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '&' if chars.peek() == Some(&'&') => {
                chars.next();
                out.push('&');
            }
            '&' => out.push('_'),
            '_' => out.push_str("__"),
            other => out.push(other),
        }
    }
    out
}

/// `keys` as a GTK accelerator string: `<Shift><Control>o`.
pub fn accel(keys: Keys) -> String {
    let mut out = String::new();
    if keys.shift {
        out.push_str("<Shift>");
    }
    if keys.primary {
        out.push_str("<Control>");
    }
    if keys.alt {
        out.push_str("<Alt>");
    }
    let name = match keys.key {
        Key::Char('.') => "period".to_string(),
        Key::Char('=') => "equal".to_string(),
        Key::Char('-') => "minus".to_string(),
        Key::Char('/') => "slash".to_string(),
        Key::Char(c) => c.to_string(),
        Key::F(n) => format!("F{n}"),
        Key::Up => "Up".into(),
        Key::Down => "Down".into(),
        Key::Home => "Home".into(),
        Key::End => "End".into(),
        Key::Delete => "Delete".into(),
        Key::Enter => "Return".into(),
    };
    out.push_str(&name);
    out
}

/// True when the command's keys are bound as an application accelerator.
pub fn is_accelerator(c: &Command) -> bool {
    c.keys.is_some()
        && c.scope == Scope::Window
        && !matches!(
            c.id,
            CommandId::Cut | CommandId::Copy | CommandId::Paste | CommandId::SelectAll
        )
}

fn item(c: &Command) -> gio::MenuItem {
    let label = mnemonic_label(c.label());
    let detailed = format!("win.{}", action_name(c.id));
    let item = gio::MenuItem::new(Some(&label), Some(&detailed));
    if let Some(keys) = c.keys
        && !is_accelerator(c)
    {
        item.set_attribute_value("accel", Some(&accel(keys).to_variant()));
    }
    item
}

/// Appends `commands` to `menu`, one section per separator group.
fn sections(menu: &gio::Menu, commands: &[&Command]) {
    let mut groups: BTreeMap<u8, gio::Menu> = BTreeMap::new();
    for c in commands {
        groups.entry(c.group).or_default().append_item(&item(c));
    }
    for section in groups.values() {
        menu.append_section(None, section);
    }
}

/// The menu bar of `program`: File, Edit, View with its Theme cascade, Help.
pub fn menubar(program: Program) -> gio::Menu {
    let all = keymap::commands(program);
    let bar = gio::Menu::new();
    for menu in [Menu::File, Menu::Edit, Menu::View, Menu::Help] {
        let sub = gio::Menu::new();
        if menu == Menu::View {
            let theme = gio::Menu::new();
            let themes: Vec<&Command> = all.iter().filter(|c| c.menu == Menu::Theme).collect();
            sections(&theme, &themes);
            let cascade = gio::Menu::new();
            cascade.append_submenu(Some(&mnemonic_label(catalog::menu(Menu::Theme))), &theme);
            sub.append_section(None, &cascade);
        }
        let own: Vec<&Command> = all.iter().filter(|c| c.menu == menu).collect();
        sections(&sub, &own);
        bar.append_submenu(Some(&mnemonic_label(catalog::menu(menu))), &sub);
    }
    bar
}

/// A context menu of `ids` in order, a new section where the keymap group
/// changes.
pub fn context(program: Program, ids: &[CommandId]) -> gio::Menu {
    let menu = gio::Menu::new();
    let mut section = gio::Menu::new();
    let mut group = None;
    for id in ids {
        let Some(c) = keymap::command(program, *id) else {
            continue;
        };
        if group.is_some_and(|g| g != c.group) {
            menu.append_section(None, &section);
            section = gio::Menu::new();
        }
        group = Some(c.group);
        section.append_item(&item(&c));
    }
    menu.append_section(None, &section);
    menu
}

/// The window actions of one program and the command each runs. A check
/// item (Debug Log File, Receive at Startup) is a stateful boolean action
/// whose state only the controller's render changes.
#[derive(Clone)]
pub struct Actions {
    plain: BTreeMap<CommandId, gio::SimpleAction>,
    checks: BTreeMap<CommandId, gio::SimpleAction>,
    theme: gio::SimpleAction,
}

impl Actions {
    /// Adds every command of `program` to `map`; activating one calls `run`.
    pub fn new(
        program: Program,
        map: &impl IsA<gio::ActionMap>,
        run: Rc<dyn Fn(CommandId)>,
    ) -> Actions {
        let mut plain = BTreeMap::new();
        let mut checks = BTreeMap::new();
        let theme = gio::SimpleAction::new_stateful(
            "theme",
            Some(glib::VariantTy::STRING),
            &"system".into(),
        );
        let on_theme = Rc::clone(&run);
        theme.connect_activate(move |_, target| {
            let id = match target.and_then(|t| t.str()) {
                Some("light") => CommandId::ThemeLight,
                Some("dark") => CommandId::ThemeDark,
                _ => CommandId::ThemeSystem,
            };
            on_theme(id);
        });
        map.add_action(&theme);
        for c in keymap::commands(program) {
            if theme_target(c.id).is_some() {
                continue;
            }
            let action = if c.item == Item::Check {
                gio::SimpleAction::new_stateful(&action_name(c.id), None, &false.into())
            } else {
                gio::SimpleAction::new(&action_name(c.id), None)
            };
            let on = Rc::clone(&run);
            let id = c.id;
            action.connect_activate(move |_, _| on(id));
            map.add_action(&action);
            if c.item == Item::Check {
                checks.insert(c.id, action);
            } else {
                plain.insert(c.id, action);
            }
        }
        Actions {
            plain,
            checks,
            theme,
        }
    }

    /// Registers the window-scope accelerators of `program` on `app`.
    pub fn accelerators(program: Program, app: &gtk4::Application) {
        for c in keymap::commands(program) {
            if let (true, Some(keys)) = (is_accelerator(&c), c.keys) {
                let name = format!("win.{}", action_name(c.id));
                app.set_accels_for_action(&name, &[accel(keys).as_str()]);
            }
        }
    }

    /// Renders the controller's enabled and check states.
    pub fn render(&self, states: &[(CommandId, Enabled, Option<bool>)]) {
        for (id, enabled, check) in states {
            if let Some(target) = theme_target(*id) {
                if *check == Some(true) {
                    self.theme.set_state(&target.to_variant());
                }
            } else if let Some(action) = self.checks.get(id) {
                let on = check.unwrap_or(false);
                if action.state().and_then(|v| v.get::<bool>()) != Some(on) {
                    action.set_state(&on.to_variant());
                }
                action.set_enabled(enabled.is_ok());
            } else if let Some(action) = self.plain.get(id) {
                action.set_enabled(enabled.is_ok());
            }
        }
    }

    /// True when the action of `id` is enabled now.
    pub fn enabled(&self, id: CommandId) -> bool {
        match theme_target(id) {
            Some(_) => self.theme.is_enabled(),
            None => self
                .plain
                .get(&id)
                .or_else(|| self.checks.get(&id))
                .is_some_and(|a| a.is_enabled()),
        }
    }
}

/// Shortcuts of the `Scope::Table` commands of `program`, for the table's
/// own controller: each calls `run`.
pub fn table_shortcuts(program: Program, run: Rc<dyn Fn(CommandId)>) -> gtk4::ShortcutController {
    let controller = gtk4::ShortcutController::new();
    for c in keymap::commands(program) {
        let (Scope::Table, Some(keys)) = (c.scope, c.keys) else {
            continue;
        };
        let on = Rc::clone(&run);
        let id = c.id;
        let action = gtk4::CallbackAction::new(move |_, _| {
            on(id);
            glib::Propagation::Stop
        });
        let trigger = gtk4::ShortcutTrigger::parse_string(&accel(keys));
        controller.add_shortcut(gtk4::Shortcut::new(trigger, Some(action)));
    }
    controller
}

/// The keyboard triggers of a context menu.
pub const CONTEXT_KEYS: [&str; 2] = ["<Shift>F10", "Menu"];

/// Binds Shift+F10 and the Menu key on `field` to open its own context
/// menu at the caret (GTK's `menu.popup` on the text widget). GTK 4 sends
/// no context-menu key event of its own to rely on.
pub fn text_context_keys(field: &impl IsA<gtk4::Widget>) {
    let target: gtk4::Widget = match field.dynamic_cast_ref::<gtk4::Editable>() {
        Some(e) => e
            .delegate()
            .map_or_else(|| field.clone().upcast(), |d| d.upcast()),
        None => field.clone().upcast(),
    };
    let controller = gtk4::ShortcutController::new();
    for trigger in CONTEXT_KEYS {
        let on = target.downgrade();
        controller.add_shortcut(gtk4::Shortcut::new(
            gtk4::ShortcutTrigger::parse_string(trigger),
            Some(gtk4::CallbackAction::new(move |_, _| {
                if let Some(t) = on.upgrade() {
                    let _ = t.activate_action("menu.popup", None);
                }
                glib::Propagation::Stop
            })),
        ));
    }
    field.add_controller(controller);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(model: &gio::MenuModel, out: &mut Vec<(String, Option<String>)>) {
        for i in 0..model.n_items() {
            let action = model
                .item_attribute_value(i, "action", None)
                .and_then(|v| v.str().map(str::to_string));
            if let Some(action) = action {
                let target = model
                    .item_attribute_value(i, "target", None)
                    .and_then(|v| v.str().map(str::to_string));
                let name = match target {
                    Some(t) => format!("{action}::{t}"),
                    None => action,
                };
                let shown = model
                    .item_attribute_value(i, "accel", None)
                    .and_then(|v| v.str().map(str::to_string));
                out.push((name, shown));
            }
            for link in ["section", "submenu"] {
                if let Some(child) = model.item_link(i, link) {
                    items(&child, out);
                }
            }
        }
    }

    #[test]
    fn the_menu_bar_holds_every_command_once() {
        for program in [Program::Send, Program::Receive] {
            let mut found = Vec::new();
            items(menubar(program).upcast_ref(), &mut found);
            let want: Vec<String> = keymap::commands(program)
                .iter()
                .map(|c| format!("win.{}", action_name(c.id)))
                .collect();
            let names: Vec<String> = found.iter().map(|(n, _)| n.clone()).collect();
            let mut sorted_want = want.clone();
            sorted_want.sort();
            let mut sorted = names.clone();
            sorted.sort();
            assert_eq!(sorted, sorted_want, "{program:?}");
            // Keys that are not accelerators are shown on the item.
            for c in keymap::commands(program) {
                let name = format!("win.{}", action_name(c.id));
                let shown = found.iter().find(|(n, _)| *n == name).unwrap().1.clone();
                let want = c.keys.filter(|_| !is_accelerator(&c)).map(accel);
                assert_eq!(shown, want, "{name}");
            }
        }
    }

    #[test]
    fn labels_accels_and_names_convert() {
        assert_eq!(mnemonic_label("Add Fol&der..."), "Add Fol_der...");
        assert_eq!(mnemonic_label("A && B_c"), "A & B__c");
        assert_eq!(action_name(CommandId::ExportCliConfig), "export-cli-config");
        assert_eq!(action_name(CommandId::ThemeDark), "theme::dark");
        let k = keymap::command(Program::Send, CommandId::TestConnection).unwrap();
        assert_eq!(accel(k.keys.unwrap()), "<Shift><Control>t");
        assert!(
            keymap::commands(Program::Send)
                .iter()
                .any(|c| c.item == Item::Check)
        );
    }
}
