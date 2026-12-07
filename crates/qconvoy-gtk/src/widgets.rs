//! Small widget helpers both windows use: accessible names from `labels`,
//! field labels, rows of widgets.

use gtk4::prelude::*;
use qconvoy_app::catalog;
use qconvoy_app::enablement::Enabled;
use qconvoy_app::keymap::{KeyForm, Program};
use qconvoy_app::labels::{self, Control};

/// The spacing unit (`layout.md` "Layout rules"): between controls in a row
/// and between the rows of a group.
pub const UNIT: i32 = 6;
/// Between groups, and the window and dialog margins.
pub const GROUP: i32 = 2 * UNIT;
/// The least height of a table's rows area: about four rows.
pub const TABLE_MIN: i32 = 112;

/// Gives every widget in `list` the height of the tallest, so the fields,
/// drop-downs and buttons of a form share one row height at every zoom.
pub fn same_height(list: &[&gtk4::Widget]) {
    let group = gtk4::SizeGroup::new(gtk4::SizeGroupMode::Vertical);
    for w in list {
        group.add_widget(*w);
    }
}

/// Sets `dropdown`'s least width to show the widest of `items`, its
/// strings, whichever is selected. Call once it is in its window, so it
/// measures in the window's font.
pub fn fit_widest(dropdown: &gtk4::DropDown, items: &[&str]) {
    let text_w = |t: &str| dropdown.create_pango_layout(Some(t)).pixel_size().0;
    let selected = usize::try_from(dropdown.selected()).unwrap_or(usize::MAX);
    let shown = items.get(selected).map_or(0, |t| text_w(t));
    let widest = items.iter().map(|t| text_w(t)).max().unwrap_or(0);
    let (_, natural, _, _) = dropdown.measure(gtk4::Orientation::Horizontal, -1);
    dropdown.set_width_request(natural.saturating_sub(shown).saturating_add(widest));
}

/// Makes `button` as wide as it is high from a later main-loop turn, once
/// its row height is known; call again after a zoom.
pub fn square_later(button: &gtk4::Button) {
    square_after(button.downgrade(), 10);
}

/// Squares the button to its height every 50 ms for `checks` checks: a
/// zoom's relayout lands on a later frame, and idle turns can all run before
/// it.
fn square_after(button: gtk4::glib::WeakRef<gtk4::Button>, checks: u8) {
    gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(50), move || {
        let Some(b) = button.upgrade() else { return };
        // The border box: `height()` leaves out the padding and border.
        let h = b
            .compute_bounds(&b)
            .map_or(0, |r| r.height().round() as i32);
        if h > 0 && b.width_request() != h {
            b.set_width_request(h);
        }
        if checks > 0 {
            square_after(b.downgrade(), checks - 1);
        }
    });
}

thread_local! {
    static STYLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The layout CSS, added to the display once: a square button has no side
/// padding (its width comes from [`square_later`]), and a wrapping row's
/// cells none, so its groups line up with the rows above.
pub fn style() {
    if STYLED.with(|done| done.replace(true)) {
        return;
    }
    let css = gtk4::CssProvider::new();
    css.load_from_string(
        "button.qconvoy-square { min-width: 0; padding-left: 0; padding-right: 0; } \
         flowbox.qconvoy-wrap > flowboxchild { padding: 0; }",
    );
    if let Some(display) = gtk4::gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &css,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

/// A tab page: its rows a unit apart inside a unit's margin.
pub fn page() -> gtk4::Box {
    let b = gtk4::Box::new(gtk4::Orientation::Vertical, UNIT);
    for side in [
        gtk4::Widget::set_margin_top,
        gtk4::Widget::set_margin_bottom,
        gtk4::Widget::set_margin_start,
        gtk4::Widget::set_margin_end,
    ] {
        side(b.upcast_ref(), UNIT);
    }
    b
}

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

/// The `:` between an address field and its port field; the port field
/// carries the name "Port" itself, with a matching placeholder.
pub fn port_separator(port: &gtk4::Entry, name: &str) -> gtk4::Label {
    port.set_placeholder_text(Some(name));
    gtk4::Label::new(Some(catalog::PORT_SEPARATOR))
}

/// A horizontal row of `children`.
pub fn row(children: &[&gtk4::Widget]) -> gtk4::Box {
    let b = gtk4::Box::new(gtk4::Orientation::Horizontal, UNIT);
    for c in children {
        b.append(*c);
    }
    b
}

/// One row of `groups` that wraps a group onto a line of its own when the
/// window is narrower than all of them; a group keeps its own alignment.
pub fn wrap_row(groups: &[&gtk4::Widget]) -> gtk4::FlowBox {
    let flow = gtk4::FlowBox::builder()
        .selection_mode(gtk4::SelectionMode::None)
        .homogeneous(false)
        .column_spacing(UNIT.unsigned_abs())
        .row_spacing(UNIT.unsigned_abs())
        .min_children_per_line(1)
        .max_children_per_line(u32::try_from(groups.len()).unwrap_or(1))
        .build();
    flow.add_css_class("qconvoy-wrap");
    style();
    for g in groups {
        flow.append(*g);
        if let Some(cell) = g.parent() {
            cell.set_focusable(false);
            cell.set_hexpand(g.hexpands());
        }
    }
    flow
}

/// A read-only path field: Browse, a drop or a command sets it.
pub fn path_field() -> gtk4::Entry {
    let e = gtk4::Entry::new();
    e.set_editable(false);
    e.set_hexpand(true);
    e.set_width_chars(16);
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
