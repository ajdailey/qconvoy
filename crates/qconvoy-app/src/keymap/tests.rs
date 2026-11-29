use std::collections::BTreeMap;

use super::*;

const PROGRAMS: [Program; 2] = [Program::Send, Program::Receive];
const FORMS: [KeyForm; 3] = [KeyForm::Windows, KeyForm::Gtk, KeyForm::Mac];

#[test]
fn mnemonics_are_unique_in_every_menu() {
    for program in PROGRAMS {
        let mut menus: BTreeMap<Menu, Vec<(char, &str)>> = BTreeMap::new();
        for c in commands(program) {
            let m = mnemonic(c.label()).unwrap_or_else(|| panic!("{:?} has no mnemonic", c.id));
            menus.entry(c.menu).or_default().push((m, c.label()));
        }
        // The Theme cascade is an item of View.
        menus.entry(Menu::View).or_default().push((
            mnemonic(menu_label(Menu::Theme)).unwrap(),
            menu_label(Menu::Theme),
        ));
        for (menu, items) in &menus {
            let mut seen = BTreeMap::new();
            for (m, label) in items {
                if let Some(other) = seen.insert(*m, *label) {
                    panic!("{program:?} {menu:?}: {label} and {other} share {m}");
                }
            }
        }
        let bar: Vec<_> = [Menu::File, Menu::Edit, Menu::View, Menu::Help]
            .iter()
            .map(|m| mnemonic(menu_label(*m)).unwrap())
            .collect();
        let mut sorted = bar.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), bar.len(), "menu bar mnemonics");
    }
}

#[test]
fn keys_are_unique_and_only_check_for_updates_has_none() {
    for program in PROGRAMS {
        for form in FORMS {
            let mut seen = BTreeMap::new();
            for c in commands(program) {
                match c.keys_for(form) {
                    None => assert_eq!(c.id, CommandId::CheckForUpdates),
                    Some(keys) => {
                        if let Some(other) = seen.insert(keys.text(form), c.id) {
                            panic!("{program:?} {form:?}: {:?} and {other:?} share keys", c.id);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn keys_use_each_platform_form() {
    let palette = command(Program::Send, CommandId::CommandPalette).unwrap();
    let text = |f| palette.keys_for(f).unwrap().text(f);
    assert_eq!(text(KeyForm::Windows), "Ctrl+Shift+P");
    assert_eq!(text(KeyForm::Gtk), "Shift+Ctrl+P");
    assert_eq!(text(KeyForm::Mac), "Cmd+Shift+P");
    let up = command(Program::Send, CommandId::MoveUp).unwrap();
    assert_eq!(
        up.keys_for(KeyForm::Windows)
            .unwrap()
            .text(KeyForm::Windows),
        "Alt+Up"
    );
    assert_eq!(
        up.keys_for(KeyForm::Mac).unwrap().text(KeyForm::Mac),
        "Cmd+Option+Up"
    );
    assert_eq!(up.scope, Scope::Table);
}

#[test]
fn labels_drop_their_marker() {
    assert_eq!(display("Check for U&pdates..."), "Check for Updates...");
    assert_eq!(display("Save && &Quit"), "Save & Quit");
    assert_eq!(mnemonic("Save && &Quit"), Some('q'));
    assert_eq!(mnemonic("No marker"), None);
}
