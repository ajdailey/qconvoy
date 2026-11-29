//! Window keys matched on the held modifiers and the key's unshifted symbol:
//! function keys and Shift with a key that is not a letter, which a GTK 4
//! accelerator matches wrongly (crate README, Menus and keys). [`bind`]
//! matches them in the window's capture phase, and
//! [`crate::menus::is_accelerator`] leaves them out of the application
//! accelerators.

use gtk4::prelude::*;
use gtk4::{gdk, gio, glib};
use qconvoy_app::keymap::{self, Key, Keys, Program, Scope};

use crate::menus::action_name;

/// True when `keys` are matched by [`bind`]: a function key, or Shift with
/// a key that is not a letter.
pub fn needs_own_match(keys: Keys) -> bool {
    match keys.key {
        Key::F(_) => true,
        Key::Char(c) => keys.shift && !c.is_ascii_alphabetic(),
        _ => false,
    }
}

/// Runs the window-scope commands of `program` whose keys
/// [`needs_own_match`], from a capture-phase key controller on `window`.
pub fn bind(program: Program, window: &gtk4::ApplicationWindow) {
    let own: Vec<(Keys, String, Option<glib::Variant>)> = keymap::commands(program)
        .into_iter()
        .filter(|c| c.scope == Scope::Window)
        .filter_map(|c| {
            let keys = c.keys.filter(|k| needs_own_match(*k))?;
            let (name, target) = gio::Action::parse_detailed_name(&action_name(c.id)).ok()?;
            Some((keys, name.to_string(), target))
        })
        .collect();
    let controller = gtk4::EventControllerKey::new();
    controller.set_propagation_phase(gtk4::PropagationPhase::Capture);
    let win = window.downgrade();
    controller.connect_key_pressed(move |ctl, key, code, state| {
        let Some(window) = win.upgrade() else {
            return glib::Propagation::Proceed;
        };
        let unshifted = WidgetExt::display(&window)
            .translate_key(
                code,
                gdk::ModifierType::empty(),
                i32::try_from(ctl.group()).unwrap_or(0),
            )
            .map_or(key, |(k, ..)| k);
        let hit = own
            .iter()
            .find(|(keys, ..)| matches(*keys, key, unshifted, state));
        match hit {
            Some((_, name, target)) if window.is_action_enabled(name) => {
                ActionGroupExt::activate_action(&window, name, target.as_ref());
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        }
    });
    window.add_controller(controller);
}

/// True when a press of `key` (`unshifted` at level 1) with `state` is
/// `keys`: the same modifiers exactly, and the same symbol.
pub fn matches(keys: Keys, key: gdk::Key, unshifted: gdk::Key, state: gdk::ModifierType) -> bool {
    use gdk::ModifierType as M;
    let held =
        state & (M::SHIFT_MASK | M::CONTROL_MASK | M::ALT_MASK | M::SUPER_MASK | M::META_MASK);
    let mut want = M::empty();
    if keys.shift {
        want |= M::SHIFT_MASK;
    }
    if keys.primary {
        want |= M::CONTROL_MASK;
    }
    if keys.alt {
        want |= M::ALT_MASK;
    }
    if held != want {
        return false;
    }
    match keys.key {
        Key::F(n) => [key, unshifted]
            .iter()
            .any(|k| k.name().is_some_and(|s| s == format!("F{n}"))),
        Key::Char(c) => [key, unshifted].iter().any(|k| k.to_unicode() == Some(c)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gdk::ModifierType as M;

    fn keys(primary: bool, shift: bool, key: Key) -> Keys {
        Keys {
            primary,
            shift,
            alt: false,
            key,
        }
    }

    #[test]
    fn shifted_digits_and_function_keys_match_on_held_modifiers() {
        let theme = keys(true, true, Key::Char('2'));
        let cs = M::CONTROL_MASK | M::SHIFT_MASK;
        assert!(matches(theme, gdk::Key::at, gdk::Key::_2, cs));
        assert!(!matches(theme, gdk::Key::_2, gdk::Key::_2, M::CONTROL_MASK));
        let guide = keys(false, false, Key::F(1));
        let options = keys(true, false, Key::F(1));
        assert!(matches(guide, gdk::Key::F1, gdk::Key::F1, M::empty()));
        assert!(!matches(guide, gdk::Key::F1, gdk::Key::F1, M::CONTROL_MASK));
        assert!(matches(
            options,
            gdk::Key::F1,
            gdk::Key::F1,
            M::CONTROL_MASK
        ));
        // Caps Lock and Num Lock do not count.
        assert!(matches(guide, gdk::Key::F1, gdk::Key::F1, M::LOCK_MASK));
        assert!(needs_own_match(theme) && needs_own_match(guide));
        assert!(!needs_own_match(keys(true, true, Key::Char('o'))));
        assert!(!needs_own_match(keys(true, false, Key::Char('.'))));
    }
}
