//! The keyboard-opened context menu of a text field: Shift+F10 and the Menu
//! key run the field's own `menu.popup`, then point its menu at the caret.
//! GTK 4 sends no context-menu key event of its own, and its keyboard
//! popup points at the whole field.

use gtk4::prelude::*;
use gtk4::{gdk, glib};

use crate::menus::CONTEXT_KEYS;

/// Binds Shift+F10 and the Menu key on `field` (an `Entry`, a
/// `PasswordEntry` or a `TextView`) to open its context menu below the
/// caret.
pub fn bind(field: &impl IsA<gtk4::Widget>) {
    let target: gtk4::Widget = match field.dynamic_cast_ref::<gtk4::Editable>() {
        Some(e) => e
            .delegate()
            .map_or_else(|| field.clone().upcast(), |d| d.upcast()),
        None => field.clone().upcast(),
    };
    // Capture phase: the text widget binds both keys to its own popup.
    let controller = gtk4::ShortcutController::new();
    controller.set_propagation_phase(gtk4::PropagationPhase::Capture);
    for trigger in CONTEXT_KEYS {
        let on = target.downgrade();
        controller.add_shortcut(gtk4::Shortcut::new(
            gtk4::ShortcutTrigger::parse_string(trigger),
            Some(gtk4::CallbackAction::new(move |_, _| {
                if let Some(t) = on.upgrade() {
                    popup_at_caret(&t);
                }
                glib::Propagation::Stop
            })),
        ));
    }
    field.add_controller(controller);
}

/// Opens `target`'s own context menu and points it at the caret.
pub fn popup_at_caret(target: &gtk4::Widget) {
    if target.activate_action("menu.popup", None).is_err() {
        return;
    }
    let (Some(rect), Some(menu)) = (caret(target), open_menu(target)) else {
        return;
    };
    menu.set_pointing_to(Some(&rect));
}

/// The caret rectangle of a `Text` or `TextView`, in its own coordinates.
pub fn caret(target: &gtk4::Widget) -> Option<gdk::Rectangle> {
    if let Some(text) = target.downcast_ref::<gtk4::Text>() {
        let at = usize::try_from(text.position()).unwrap_or(0);
        let (strong, _) = text.compute_cursor_extents(at);
        return Some(rect(strong.x(), strong.y(), strong.height()));
    }
    let view = target.downcast_ref::<gtk4::TextView>()?;
    let buffer = view.buffer();
    let at = view.iter_location(&buffer.iter_at_mark(&buffer.get_insert()));
    let (x, y) = view.buffer_to_window_coords(gtk4::TextWindowType::Widget, at.x(), at.y());
    Some(gdk::Rectangle::new(x, y, 1, at.height().max(1)))
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "widget coordinates fit in i32"
)]
fn rect(x: f32, y: f32, height: f32) -> gdk::Rectangle {
    gdk::Rectangle::new(
        x.round() as i32,
        y.round() as i32,
        1,
        (height.round() as i32).max(1),
    )
}

/// The visible menu popover among `target`'s children.
fn open_menu(target: &gtk4::Widget) -> Option<gtk4::PopoverMenu> {
    std::iter::successors(target.first_child(), |w| w.next_sibling())
        .filter_map(|w| w.downcast::<gtk4::PopoverMenu>().ok())
        .find(|m| m.is_visible())
}
