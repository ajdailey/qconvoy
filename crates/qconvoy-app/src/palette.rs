//! View > Command Palette over the one keymap table.
//!
//! [`entries`] lists every menu command of a program in menu order, with
//! its menu path, its keys in the platform's form and its enabled state from
//! the controller, then one entry per profile. [`filter`] keeps the entries
//! whose name holds the query's characters in order, ignoring case and
//! blanks, else whose menu path and name do, best score first; among equal
//! scores an enabled entry ranks before a disabled one, then menu order. A
//! disabled entry is listed and does not run.

use crate::catalog;
use crate::enablement::Enabled;
use crate::keymap::{self, CommandId, KeyForm, Program};

/// What an entry runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// A menu command.
    Command(CommandId),
    /// Switch to the profile at this index of the list.
    Profile(usize),
}

/// One palette row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// What it runs.
    pub target: Target,
    /// The name shown, without a mnemonic marker.
    pub name: String,
    /// The menu path: `File`, `View > Theme`.
    pub group: String,
    /// Keys in the platform's form; the Keys column.
    pub keys: Option<String>,
    /// Enabled, or the reason shown as the row's tooltip.
    pub enabled: Enabled,
}

/// Every entry of `program`: commands in menu order, the palette itself
/// left out, then `profiles` in list order.
pub fn entries(
    program: Program,
    form: KeyForm,
    state: impl Fn(CommandId) -> Enabled,
    profiles: &[String],
    switch: Enabled,
) -> Vec<Entry> {
    let commands = keymap::commands(program)
        .into_iter()
        .filter(|c| c.id != CommandId::CommandPalette)
        .map(|c| Entry {
            target: Target::Command(c.id),
            name: keymap::display(c.label()),
            group: catalog::menu_path(c.menu),
            keys: c.keys_for(form).map(|k| k.text(form)),
            enabled: state(c.id),
        });
    let profiles = profiles.iter().enumerate().map(|(i, name)| Entry {
        target: Target::Profile(i),
        name: match program {
            Program::Send => catalog::palette_connect(name),
            Program::Receive => catalog::palette_receive(name),
        },
        group: catalog::PALETTE_PROFILES.to_string(),
        keys: None,
        enabled: switch,
    });
    commands.chain(profiles).collect()
}

/// The entries `query` matches, best first, then enabled before disabled,
/// then menu order; every entry for a blank query.
pub fn filter(entries: &[Entry], query: &str) -> Vec<Entry> {
    let mut scored: Vec<(u32, usize, &Entry)> = entries
        .iter()
        .enumerate()
        .filter_map(|(i, e)| {
            score(query, &e.name)
                .or_else(|| score(query, &format!("{} {}", e.group, e.name)))
                .map(|s| (s, i, e))
        })
        .collect();
    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then(a.2.enabled.is_err().cmp(&b.2.enabled.is_err()))
            .then(a.1.cmp(&b.1))
    });
    scored.into_iter().map(|(_, _, e)| e.clone()).collect()
}

/// Scores `text` against `query`, taking each query character at its first
/// place after the previous one: 1 per character, 3 more right after the
/// previous match, 5 more at the start of a word. `None` when `text` does
/// not hold the characters in order; 0 for a blank query.
pub fn score(query: &str, text: &str) -> Option<u32> {
    let text: Vec<char> = text.chars().collect();
    let mut score = 0u32;
    let mut at = 0usize;
    let mut previous: Option<usize> = None;
    for wanted in query.chars().filter(|c| !c.is_whitespace()) {
        let wanted = wanted.to_lowercase().collect::<String>();
        let found = text
            .iter()
            .enumerate()
            .skip(at)
            .find(|(_, c)| c.to_lowercase().collect::<String>() == wanted)
            .map(|(i, _)| i)?;
        score = score.saturating_add(1);
        if previous.is_some_and(|p| p.saturating_add(1) == found) {
            score = score.saturating_add(3);
        }
        let word_start = found
            .checked_sub(1)
            .and_then(|p| text.get(p))
            .is_none_or(|c| !c.is_alphanumeric());
        if word_start {
            score = score.saturating_add(5);
        }
        previous = Some(found);
        at = found.saturating_add(1);
    }
    Some(score)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enablement::Reason;

    fn send_entries() -> Vec<Entry> {
        let state = |id| match id {
            CommandId::Send => Err(Reason::NoKey),
            _ => Ok(()),
        };
        entries(
            Program::Send,
            KeyForm::Windows,
            state,
            &["Office".to_string()],
            Ok(()),
        )
    }

    #[test]
    fn entries_follow_the_keymap_and_the_controller() {
        let all = send_entries();
        let ids: Vec<_> = keymap::commands(Program::Send)
            .iter()
            .map(|c| c.id)
            .filter(|id| *id != CommandId::CommandPalette)
            .collect();
        assert_eq!(all.len(), ids.len() + 1);
        for (entry, id) in all.iter().zip(&ids) {
            assert_eq!(entry.target, Target::Command(*id));
        }
        let send = all.iter().find(|e| e.name == "Send").unwrap();
        assert_eq!(send.enabled, Err(Reason::NoKey));
        assert_eq!(send.keys.as_deref(), Some("Ctrl+Enter"));
        let light = all.iter().find(|e| e.name == "Light").unwrap();
        assert_eq!(light.group, "View > Theme");
        let updates = all
            .iter()
            .find(|e| e.name == "Check for Updates...")
            .unwrap();
        assert_eq!((updates.group.as_str(), &updates.keys), ("Help", &None));
        let last = all.last().unwrap();
        assert_eq!(
            (last.target, last.name.as_str()),
            (Target::Profile(0), "Connect: Office")
        );
        let receive = entries(
            Program::Receive,
            KeyForm::Gtk,
            |_| Ok(()),
            &["Lab".into()],
            Ok(()),
        );
        assert_eq!(receive.last().unwrap().name, "Receive: Lab");
    }

    #[test]
    fn letters_in_order_filter_and_rank() {
        let all = send_entries();
        let names = |q| {
            filter(&all, q)
                .into_iter()
                .map(|e| e.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names("cfu").first().map(String::as_str),
            Some("Check for Updates...")
        );
        assert_eq!(names("").len(), all.len());
        assert!(names("zzz").is_empty());
        // The menu path matches too: "theme dark" finds Dark under View > Theme.
        assert_eq!(
            names("theme dark").first().map(String::as_str),
            Some("Dark")
        );
        assert_eq!(names("OFFICE"), vec!["Connect: Office"]);
        assert_eq!(score("ab", "a b"), Some(12));
        assert_eq!(score("ab", "ab"), Some(10));
        assert_eq!(score("ba", "ab"), None);
    }

    #[test]
    fn equal_scores_rank_enabled_before_disabled_then_menu_order() {
        let all = send_entries();
        // Every entry scores 0 on a blank query: Send, disabled, moves
        // behind every enabled entry and keeps its menu order among the
        // disabled ones.
        let names: Vec<String> = filter(&all, "").into_iter().map(|e| e.name).collect();
        assert_eq!(names.last().map(String::as_str), Some("Send"));
        let enabled: Vec<&str> = all
            .iter()
            .filter(|e| e.enabled.is_ok())
            .map(|e| e.name.as_str())
            .collect();
        assert_eq!(names[..enabled.len()], enabled[..]);
        // "s" scores Send and Show Key alike (a word start); the enabled
        // Show Key ranks first although Send comes first in the menu.
        let s: Vec<String> = filter(&all, "s").into_iter().map(|e| e.name).collect();
        let at = |n: &str| s.iter().position(|x| x == n).unwrap();
        assert!(at("Show Key...") < at("Send"), "{s:?}");
    }
}
