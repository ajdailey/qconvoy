//! Small widget helpers both windows use: accessible names from `labels`,
//! field labels, rows of widgets.

use gtk4::prelude::*;
use qconvoy_app::catalog;
use qconvoy_app::enablement::Enabled;
use qconvoy_app::keymap::{KeyForm, Program};
use qconvoy_app::labels::{self, Control};

/// Gives `widget` the accessible name and description of `control`.
pub fn describe(widget: &impl IsA<gtk4::Accessible>, control: Control) {
    let l = labels::label(control);
    widget.update_property(&[
        gtk4::accessible::Property::Label(l.name),
        gtk4::accessible::Property::Description(l.hint),
    ]);
}

/// A right-aligned label naming `field`, which it labels for a screen
/// reader.
pub fn field_label(text: &str, field: &impl IsA<gtk4::Accessible>) -> gtk4::Label {
    let l = gtk4::Label::new(Some(text));
    l.set_xalign(1.0);
    field.update_relation(&[gtk4::accessible::Relation::LabelledBy(&[l.upcast_ref()])]);
    l
}

/// A horizontal row of `children`.
pub fn row(children: &[&gtk4::Widget]) -> gtk4::Box {
    let b = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    for c in children {
        b.append(*c);
    }
    b
}

/// A read-only path field: Browse, a drop or a command sets it.
pub fn path_field() -> gtk4::Entry {
    let e = gtk4::Entry::new();
    e.set_editable(false);
    e.set_hexpand(true);
    e
}

/// Sets `entry` to `text` unless it shows it already, so no change signal
/// fires for an unchanged value.
pub fn set_text(entry: &gtk4::Entry, text: &str) {
    if entry.text() != text {
        entry.set_text(text);
    }
}

/// Renders `control`'s enabled state on `widget`: its sensitivity, the
/// tooltip of `labels::tooltip` (the disabled reason, or the hint with GTK
/// keys), and the accessible description (the reason, or the hint).
pub fn render(widget: &gtk4::Widget, program: Program, control: Control, enabled: Enabled) {
    widget.set_sensitive(enabled.is_ok());
    let tip = labels::tooltip(program, control, KeyForm::Gtk, enabled);
    if widget.tooltip_text().as_deref() != Some(tip.as_str()) {
        widget.set_tooltip_text(Some(&tip));
        let description = match enabled {
            Ok(()) => labels::label(control).hint,
            Err(reason) => catalog::reason(reason),
        };
        widget.update_property(&[gtk4::accessible::Property::Description(description)]);
    }
}
