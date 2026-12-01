//! Text tables: the Received log and the lists of the dialogs. A table is
//! cell-based over its own data source ([`sys::Table`]), so a row costs
//! nothing until it shows, and a cut cell shows its full text on hover
//! through AppKit's cell expansion.

use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2::sel;
use objc2_app_kit::{
    NSBorderType, NSScrollView, NSTableColumn, NSTableColumnResizingOptions, NSTableViewStyle,
};
use objc2_foundation::NSPoint;
use objc2_foundation::{NSIndexSet, NSObjectProtocol, NSString};

use crate::sys::{self, KeyPress, Table, mtm};
use crate::widgets::{self, Weight};

/// The space a cell adds to its text's width.
const PAD: f64 = 12.0;

/// A table with `columns` (title, sample cell text) in a scroll view with
/// a bordered frame; the vertical scroll bar shows only while rows
/// overflow.
pub fn new(columns: &[(&str, &str)]) -> (Retained<NSScrollView>, Retained<Table>) {
    let table = Table::new();
    for (i, (title, _)) in columns.iter().enumerate() {
        let c = NSTableColumn::initWithIdentifier(
            NSTableColumn::alloc(mtm()),
            &NSString::from_str(&i.to_string()),
        );
        c.setTitle(&NSString::from_str(title));
        c.setEditable(false);
        c.setResizingMask(NSTableColumnResizingOptions::UserResizingMask);
        table.addTableColumn(&c);
    }
    if table.respondsToSelector(sel!(setStyle:)) {
        table.setStyle(NSTableViewStyle::FullWidth);
    }
    table.setUsesAlternatingRowBackgroundColors(true);
    table.setAllowsColumnReordering(false);
    let scroll = NSScrollView::new(mtm());
    scroll.setDocumentView(Some(&table));
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setBorderType(NSBorderType::BezelBorder);
    zoom(&table);
    (scroll, table)
}

/// Sets the cell font and row height for the zoom.
pub fn zoom(table: &Table) {
    let font = widgets::font(Weight::Body);
    for c in table.tableColumns().iter() {
        sys::set_cell_font(&c, &font);
    }
    table.setRowHeight(
        (font.ascender() - font.descender() + font.leading()).ceil() + widgets::scaled(4.0),
    );
}

/// The width of `text` in the body font, plus the cell padding.
fn text_width(text: &str) -> f64 {
    let l = widgets::label(text);
    widgets::fit(&l).width + widgets::scaled(PAD)
}

/// Gives every column but `fill` the wider of its title and its sample, and
/// `fill` the rest of `width`.
pub fn fit_columns(table: &Table, columns: &[(&str, &str)], fill: usize, width: f64) {
    let cols = table.tableColumns();
    let spacing = table.intercellSpacing().width;
    let mut used = 0.0;
    for (i, (title, sample)) in columns.iter().enumerate() {
        if i == fill {
            continue;
        }
        let w = text_width(title).max(text_width(sample));
        if let Some(c) = cols.iter().nth(i) {
            c.setWidth(w);
        }
        used += w + spacing;
    }
    if let Some(c) = cols.iter().nth(fill) {
        let w = (width - used - spacing - widgets::scaled(2.0))
            .max(text_width(columns.get(fill).map_or("", |c| c.0)));
        c.setWidth(w);
    }
}

/// `columns` as the borrowed pairs [`new`] and [`fit_columns`] take.
pub fn borrowed(columns: &[(String, String)]) -> Vec<(&str, &str)> {
    columns
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect()
}

/// The selected rows, ascending.
pub fn selected(table: &Table) -> Vec<usize> {
    sys::indexes(&table.selectedRowIndexes())
}

/// Selects row `row` alone and shows it.
pub fn select(table: &Table, row: usize) {
    table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(row), false);
    if let Ok(r) = isize::try_from(row) {
        table.scrollRowToVisible(r);
    }
}

/// How far above the requested point AppKit shows a pop-up menu's top
/// (6 pt, measured on the macOS 15 runners by QLogg); a keyboard menu asks
/// for a point this much lower, so its top lands on the row's bottom.
pub const POPUP_RISE: f64 = 6.0;

/// F10 and AppKit's Menu key.
const F10: char = '\u{F70D}';
const MENU: char = '\u{F735}';

/// Opens the row menu of `table` at [`menu_point`].
pub fn keyboard_menu(table: &Table) {
    if let Some(menu) = table.menu() {
        sys::popup(&menu, menu_point(table), table);
    }
}

/// Where a keyboard-opened row menu is requested: below the first selected
/// row at the left edge of its first cell, or at the table's top left
/// without a selection, lowered by [`POPUP_RISE`].
pub fn menu_point(table: &Table) -> NSPoint {
    match selected(table)
        .first()
        .and_then(|r| isize::try_from(*r).ok())
    {
        Some(row) => {
            let cell = table.frameOfCellAtColumn_row(0, row);
            NSPoint::new(cell.origin.x, cell.origin.y + cell.size.height + POPUP_RISE)
        }
        None => {
            let v = table.visibleRect();
            NSPoint::new(v.origin.x, v.origin.y + POPUP_RISE)
        }
    }
}

/// True for a press that opens the row menu: Shift+F10 or the Menu key.
pub fn opens_menu(k: KeyPress) -> bool {
    (k.key == F10 && k.shift && !k.command && !k.option && !k.control) || k.key == MENU
}
