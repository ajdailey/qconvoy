//! Send table row drag: a `GtkDragSource` on every cell and one
//! `GtkDropTarget` on the table's scrolled window.
//!
//! A drag from a selected row carries the selection, from another row that
//! row alone, which it selects first. The drag's value is a [`RowDrag`], a
//! boxed type local to this process, so no other program reads or sends
//! one. The drop target takes a [`RowDrag`] (move) or files and folders from
//! outside (copy). While a drag is over the table a line shows the drop
//! position, and within [`EDGE`] of the top or bottom edge the table
//! scrolls. A drop hands the position to the controller: `drag` moves the
//! rows, `add_paths` queues the files there. The order is the controller's;
//! the view renders it.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gtk4::prelude::*;
use gtk4::{gdk, gio, glib};

use super::App;
use crate::table::OnCell;

/// The rows a drag inside the Send table moves, by index.
#[derive(Debug, Clone, PartialEq, Eq, glib::Boxed)]
#[boxed_type(name = "QConvoySendRowDrag")]
pub struct RowDrag(pub Vec<usize>);

/// Distance from the table's top or bottom edge, in pixels, that scrolls it
/// during a drag.
pub const EDGE: f64 = 24.0;
const SCROLL_STEP: f64 = 16.0;
const SCROLL_EVERY: Duration = Duration::from_millis(30);

/// A cell widget and the list item it shows.
type CellItem = (glib::WeakRef<gtk4::Widget>, glib::WeakRef<gtk4::ListItem>);

/// The registered cells. Dead entries are dropped when the list reaches
/// `prune_at`, which is then twice the live count; a sweep on every push is
/// quadratic in the 600 or so cells of a first fill.
#[derive(Default)]
struct Cells {
    list: Vec<CellItem>,
    prune_at: usize,
}

impl Cells {
    fn push(&mut self, cell: CellItem) {
        if self.list.len() >= self.prune_at {
            self.list.retain(|(w, _)| w.upgrade().is_some());
            self.prune_at = self.list.len().saturating_mul(2).max(64);
        }
        self.list.push(cell);
    }
}

/// Each cell widget with its list item, for the drop position.
#[derive(Default)]
pub struct Drag {
    cells: Rc<RefCell<Cells>>,
    scroll: Rc<Cell<f64>>,
    scrolling: Rc<Cell<bool>>,
}

impl Drag {
    /// The cell hook of the table's columns: registers the cell and gives
    /// it a drag source over `selection`.
    pub fn on_cell(&self, selection: &gtk4::MultiSelection) -> OnCell {
        let cells = Rc::clone(&self.cells);
        let selection = selection.downgrade();
        Rc::new(move |widget, item| {
            cells
                .borrow_mut()
                .push((widget.downgrade(), item.downgrade()));
            let source = gtk4::DragSource::new();
            source.set_actions(gdk::DragAction::MOVE);
            let item = item.downgrade();
            let selection = selection.clone();
            let shown = widget.downgrade();
            source.connect_prepare(move |source, _, _| {
                let (item, selection) = (item.upgrade()?, selection.upgrade()?);
                let at = item.position();
                if at == gtk4::INVALID_LIST_POSITION {
                    return None;
                }
                if !item.is_selected() {
                    selection.select_item(at, true);
                }
                let rows: Vec<usize> = crate::table::selected(&selection)
                    .into_iter()
                    .filter_map(|i| usize::try_from(i).ok())
                    .collect();
                if let Some(w) = shown.upgrade() {
                    source.set_icon(Some(&gtk4::WidgetPaintable::new(Some(&w))), 0, 0);
                }
                Some(gdk::ContentProvider::for_value(&RowDrag(rows).to_value()))
            });
            widget.add_controller(source);
        })
    }

    /// The live cells with their row positions.
    fn rows(&self) -> Vec<(gtk4::Widget, u32)> {
        self.cells
            .borrow()
            .list
            .iter()
            .filter_map(|(w, i)| Some((w.upgrade()?, i.upgrade()?.position())))
            .filter(|(w, at)| w.is_mapped() && *at != gtk4::INVALID_LIST_POSITION)
            .collect()
    }
}

/// The drop line over the table, hidden until a drag is over it.
pub fn drop_line() -> gtk4::Box {
    let line = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    line.add_css_class("qconvoy-drop-line");
    line.set_valign(gtk4::Align::Start);
    line.set_height_request(2);
    line.set_can_target(false);
    line.set_visible(false);
    line
}

/// The drop position at `y` in the scrolled window's coordinates, as the
/// index of the row the drop lands before; `n` drops at the end. Over a
/// row's upper half it is that row, over its lower half the next; above
/// every row the first visible row, below every row the end. A row spans
/// its cells plus half the padding to each neighbor, so a pointer over the
/// padding between two cells still falls on a row.
pub fn drop_index(app: &App, y: f64) -> (usize, Option<f64>) {
    let n = usize::try_from(app.w.store().n_items()).unwrap_or(0);
    let scroll = &app.w.table_scroll;
    // Each visible row's position, top and bottom, in row order.
    let mut bands: Vec<(u32, f64, f64)> = Vec::new();
    for (cell, at) in app.drag.rows() {
        let Some(b) = cell.compute_bounds(scroll) else {
            continue;
        };
        let (top, bottom) = (f64::from(b.y()), f64::from(b.y() + b.height()));
        match bands.iter_mut().find(|(p, _, _)| *p == at) {
            Some(band) => {
                band.1 = band.1.min(top);
                band.2 = band.2.max(bottom);
            }
            None => bands.push((at, top, bottom)),
        }
    }
    bands.sort_by_key(|(at, _, _)| *at);
    let pad = bands
        .windows(2)
        .find_map(|w| {
            w.get(1)
                .zip(w.first())
                .map(|(next, cur)| (next.1 - cur.2).max(0.0) / 2.0)
        })
        .unwrap_or(0.0);
    for (at, top, bottom) in &bands {
        let (top, bottom) = (top - pad, bottom + pad);
        if y >= top && y < bottom {
            let index = usize::try_from(*at).unwrap_or(n);
            return if y >= (top + bottom) / 2.0 {
                (index.saturating_add(1).min(n), Some(bottom))
            } else {
                (index, Some(top))
            };
        }
    }
    match bands.first() {
        Some((at, top, _)) if y < top - pad => (usize::try_from(*at).unwrap_or(0), Some(top - pad)),
        _ => (n, None),
    }
}

/// Runs a drop of `value` at position `to`: a [`RowDrag`] moves its rows,
/// files and folders queue there. False for any other value.
pub fn drop_value(app: &App, value: &glib::Value, to: usize) -> bool {
    if let Ok(rows) = value.get::<RowDrag>() {
        app.frame.shell.with("drop-rows", |c| c.drag(&rows.0, to));
        return true;
    }
    if let Ok(list) = value.get::<gdk::FileList>() {
        let paths: Vec<PathBuf> = list.files().iter().filter_map(gio::File::path).collect();
        app.frame
            .shell
            .with("drop-files", |c| c.add_paths(paths, Some(to)));
        return true;
    }
    false
}

fn show_line(app: &App, y: f64) {
    let (_, at) = drop_index(app, y);
    let line = &app.w.drop_line;
    match at {
        #[allow(clippy::cast_possible_truncation, reason = "a widget coordinate")]
        Some(y) => {
            line.set_margin_top((y as i32 - 1).max(0));
            line.set_visible(true);
        }
        None => line.set_visible(false),
    }
}

/// Scrolls the table while a drag is within [`EDGE`] of an edge.
fn edge_scroll(app: &Rc<App>, y: f64) {
    let height = f64::from(app.w.table_scroll.height());
    let step = if y < EDGE {
        -SCROLL_STEP
    } else if y > height - EDGE {
        SCROLL_STEP
    } else {
        0.0
    };
    app.drag.scroll.set(step);
    if step == 0.0 || app.drag.scrolling.replace(true) {
        return;
    }
    let weak = Rc::downgrade(app);
    glib::timeout_add_local(SCROLL_EVERY, move || {
        let Some(app) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        let step = app.drag.scroll.get();
        if step == 0.0 {
            app.drag.scrolling.set(false);
            return glib::ControlFlow::Break;
        }
        let adj = app.w.table_scroll.vadjustment();
        adj.set_value(adj.value() + step);
        glib::ControlFlow::Continue
    });
}

fn end(app: &App) {
    app.drag.scroll.set(0.0);
    app.w.drop_line.set_visible(false);
}

/// Connects the table's drop target.
pub fn connect(app: &Rc<App>) {
    let target = gtk4::DropTarget::new(
        glib::Type::INVALID,
        gdk::DragAction::COPY | gdk::DragAction::MOVE,
    );
    target.set_types(&[RowDrag::static_type(), gdk::FileList::static_type()]);
    let weak = Rc::downgrade(app);
    let motion = move |target: &gtk4::DropTarget, y: f64| {
        let Some(app) = weak.upgrade() else {
            return gdk::DragAction::empty();
        };
        show_line(&app, y);
        edge_scroll(&app, y);
        let internal = target
            .current_drop()
            .is_some_and(|d| d.formats().contains_type(RowDrag::static_type()));
        if internal {
            gdk::DragAction::MOVE
        } else {
            gdk::DragAction::COPY
        }
    };
    let on_motion = motion.clone();
    target.connect_enter(move |t, _, y| on_motion(t, y));
    target.connect_motion(move |t, _, y| motion(t, y));
    let weak = Rc::downgrade(app);
    target.connect_leave(move |_| {
        if let Some(app) = weak.upgrade() {
            end(&app);
        }
    });
    let weak = Rc::downgrade(app);
    target.connect_drop(move |_, value, _, y| {
        let Some(app) = weak.upgrade() else {
            return false;
        };
        end(&app);
        let (to, _) = drop_index(&app, y);
        drop_value(&app, value, to)
    });
    app.w.table_scroll.add_controller(target);
}

/// The drop line's style, added once per display.
pub fn style() {
    let css = gtk4::CssProvider::new();
    css.load_from_string(".qconvoy-drop-line { background-color: @theme_selected_bg_color; }");
    if let Some(display) = gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &css,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}
