//! What the Send table and the Received log share: text columns over a row
//! GObject, the context menu and its keys.
//!
//! A right click opens the context menu at the pointer, after the cell under
//! it has selected its row unless that row is selected. Shift+F10 and the
//! Menu key open it below the focused row at the left edge of the row's
//! first text, or at the table's top left with no focused row, never at the
//! pointer (GTK 4 sends no keyboard menu event).

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{gdk, glib};
use qconvoy_app::keymap::{CommandId, Program};

use crate::menus;

/// Sizes `table`'s columns from a later main-loop turn, once its font is
/// known: each column with a sample fits the wider of its title and the
/// sample, plus padding; a column without one expands into the rest. Call
/// again after a zoom.
pub fn fit_columns_later(
    table: &gtk4::ColumnView,
    columns: &'static [(&'static str, &'static str)],
) {
    let table = table.downgrade();
    glib::idle_add_local_once(move || {
        let Some(table) = table.upgrade() else { return };
        let list = table.columns();
        for (i, (title, sample)) in (0u32..).zip(columns) {
            let Some(column) = list.item(i).and_downcast::<gtk4::ColumnViewColumn>() else {
                continue;
            };
            if sample.is_empty() {
                column.set_expand(true);
                continue;
            }
            let width = |text: &str| table.create_pango_layout(Some(text)).pixel_size().0;
            // The cell's and the header's padding, both sides.
            column.set_fixed_width(width(title).max(width(sample)).saturating_add(24));
        }
    });
}

/// Called with each new cell widget and its list item, for the Send
/// table's row drag.
pub type OnCell = Rc<dyn Fn(&gtk4::Widget, &gtk4::ListItem)>;

/// A column of the `property` text of rows of type `R`; a truncated cell
/// shows its full text as tooltip.
pub fn text_column<R: IsA<glib::Object>>(
    title: &str,
    property: &'static str,
    expand: bool,
    selection: &gtk4::SelectionModel,
    on_cell: Option<OnCell>,
) -> gtk4::ColumnViewColumn {
    let factory = gtk4::SignalListItemFactory::new();
    let selection = selection.downgrade();
    factory.connect_setup(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk4::ListItem>() else {
            return;
        };
        let label = gtk4::Label::new(None);
        label.set_xalign(0.0);
        label.set_ellipsize(gtk4::pango::EllipsizeMode::Middle);
        item.set_child(Some(&label));
        let text = item
            .property_expression("item")
            .chain_property::<R>(property);
        text.bind(&label, "label", gtk4::Widget::NONE);
        // Asked on hover: a bound tooltip per cell is about 40 % of a
        // table fill under X11.
        label.set_has_tooltip(true);
        label.connect_query_tooltip(|label, _, _, _, tip| {
            let cut = label.layout().is_ellipsized();
            if cut {
                tip.set_text(Some(&label.text()));
            }
            cut
        });
        let click = gtk4::GestureClick::new();
        click.set_button(gdk::BUTTON_SECONDARY);
        let cell = item.downgrade();
        let selection = selection.clone();
        click.connect_pressed(move |_, _, _, _| {
            if let (Some(cell), Some(selection)) = (cell.upgrade(), selection.upgrade()) {
                let at = cell.position();
                if at != gtk4::INVALID_LIST_POSITION && !cell.is_selected() {
                    selection.select_item(at, true);
                }
            }
        });
        label.add_controller(click);
        if let Some(on_cell) = &on_cell {
            on_cell(label.upcast_ref(), item);
        }
    });
    let column = gtk4::ColumnViewColumn::new(Some(title), Some(factory));
    column.set_expand(expand);
    column.set_resizable(true);
    column
}

/// Indices of the selected rows of `selection`.
pub fn selected(selection: &impl IsA<gtk4::SelectionModel>) -> Vec<u32> {
    let set = selection.selection();
    match gtk4::BitsetIter::init_first(&set) {
        Some((rest, first)) => std::iter::once(first).chain(rest).collect(),
        None => Vec::new(),
    }
}

/// A context menu of `ids` owned by `table`.
pub fn context_menu(
    program: Program,
    ids: &[CommandId],
    table: &gtk4::ColumnView,
) -> gtk4::PopoverMenu {
    let context = gtk4::PopoverMenu::from_model(Some(&menus::context(program, ids)));
    context.set_parent(table);
    context.set_has_arrow(false);
    context.set_halign(gtk4::Align::Start);
    let unparent = context.clone();
    table.connect_destroy(move |_| unparent.unparent());
    context
}

/// Opens `menu` pointing at `(x, y)` in its table's coordinates.
pub fn popup(menu: &gtk4::PopoverMenu, x: f64, y: f64) {
    #[allow(clippy::cast_possible_truncation, reason = "a widget coordinate")]
    let at = gdk::Rectangle::new(x as i32, y as i32, 1, 1);
    menu.set_pointing_to(Some(&at));
    menu.popup();
}

fn first_label(w: &gtk4::Widget) -> Option<gtk4::Label> {
    if let Some(l) = w.downcast_ref::<gtk4::Label>() {
        return Some(l.clone());
    }
    let mut child = w.first_child();
    while let Some(c) = child {
        if let Some(l) = first_label(&c) {
            return Some(l);
        }
        child = c.next_sibling();
    }
    None
}

/// Where a keyboard-opened menu points, in `table` coordinates: the left
/// edge of the focused row's first text on the row's bottom edge, clamped
/// into the table; the table's top left without a focused row.
pub fn focus_point(window: &impl IsA<gtk4::Window>, table: &gtk4::ColumnView) -> (f64, f64) {
    let table_widget: &gtk4::Widget = table.upcast_ref();
    let row = GtkWindowExt::focus(window.as_ref())
        .filter(|f| f.is_ancestor(table) && f != table_widget)
        .and_then(|f| {
            // The focus is a row or one of its cells: take the row.
            let mut row = f.clone();
            while let Some(p) = row.parent() {
                if p.parent().as_ref() == Some(table_widget) {
                    break;
                }
                row = p;
            }
            row.compute_bounds(table).map(|b| (row, b))
        });
    let Some((row, bounds)) = row else {
        return (0.0, 0.0);
    };
    let x = first_label(&row)
        .and_then(|l| l.compute_bounds(table))
        .map_or(f64::from(bounds.x()), |b| f64::from(b.x()));
    let bottom = f64::from(bounds.y() + bounds.height());
    let height = f64::from(table.height());
    (x.max(0.0), bottom.clamp(0.0, height.max(0.0)))
}

/// Binds the context menu of `table`: the `Scope::Table` keys of
/// `program`, Shift+F10 and the Menu key, and the right click.
pub fn connect_context(
    program: Program,
    window: &gtk4::ApplicationWindow,
    table: &gtk4::ColumnView,
    menu: &gtk4::PopoverMenu,
    run: Rc<dyn Fn(CommandId)>,
) {
    let keys = menus::table_shortcuts(program, run);
    for trigger in menus::CONTEXT_KEYS {
        let window = window.downgrade();
        let table_ref = table.downgrade();
        let menu_ref = menu.downgrade();
        keys.add_shortcut(gtk4::Shortcut::new(
            gtk4::ShortcutTrigger::parse_string(trigger),
            Some(gtk4::CallbackAction::new(move |_, _| {
                if let (Some(w), Some(t), Some(m)) =
                    (window.upgrade(), table_ref.upgrade(), menu_ref.upgrade())
                {
                    let (x, y) = focus_point(&w, &t);
                    popup(&m, x, y);
                }
                glib::Propagation::Stop
            })),
        ));
    }
    table.add_controller(keys);
    let click = gtk4::GestureClick::new();
    click.set_button(gdk::BUTTON_SECONDARY);
    let menu_ref = menu.downgrade();
    click.connect_pressed(move |_, _, x, y| {
        if let Some(m) = menu_ref.upgrade() {
            popup(&m, x, y);
        }
    });
    table.add_controller(click);
}
