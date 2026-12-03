//! Send table row drag, drops from other programs, and the table's custom
//! drawing.
//!
//! `LVN_BEGINDRAG` starts a row drag of the selection, or of the row under
//! the pointer alone, which it selects first; the main window takes the
//! mouse capture until the button is released, Escape is pressed or the
//! capture is lost. Files and folders dragged from Explorer reach the table
//! through its OLE drop target ([`FileDrop`]); a key file dropped on the
//! key field is read as the key file ([`KeyDrop`]). While either drag is
//! over the table, a line drawn after the list paints shows the drop
//! position, the nearest gap between rows, and within [`EDGE`] logical
//! pixels of the top or bottom edge the rows scroll every
//! [`SCROLL_EVERY_MS`]. A drop hands the position to the controller:
//! `drag` for rows, `add_paths` for files and folders, which queue there.
//! The order is the controller's; the view renders it.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};

use qconvoy_app::keymap::CommandId;

use super::App;
use crate::sys::controls::{self, CustomDraw};
use crate::sys::droptarget::DropHandler;
use crate::sys::{Hwnd, Rect, rows};

/// The Progress column.
pub const PROGRESS: usize = 3;
/// The edge-scroll timer of the main window, distinct from the frame's
/// timer ids.
pub const SCROLL_TIMER: usize = 3;
/// Distance from the table's top or bottom edge, in logical pixels, that
/// scrolls it during a drag.
pub const EDGE: i32 = 24;
/// How often the table scrolls while the pointer stays near an edge.
pub const SCROLL_EVERY_MS: u32 = 30;

/// The drop line and progress fill, `#0078D7` as `0x00BBGGRR`.
const ACCENT: u32 = 0x00D7_7800;

/// What drags over the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// Nothing.
    None,
    /// The table's own rows, with the mouse captured.
    Rows,
    /// Files from another program.
    Files,
}

/// The drag over the Send table.
pub struct Drag {
    source: Cell<Source>,
    rows: RefCell<Vec<usize>>,
    line: Cell<Option<usize>>,
    /// The pointer's client y in the table.
    pointer: Cell<i32>,
}

impl Default for Drag {
    fn default() -> Drag {
        Drag {
            source: Cell::new(Source::None),
            rows: RefCell::new(Vec::new()),
            line: Cell::new(None),
            pointer: Cell::new(0),
        }
    }
}

impl Drag {
    /// True during a row drag.
    pub fn active(&self) -> bool {
        self.source.get() == Source::Rows
    }

    /// The drop position the line shows.
    pub fn line(&self) -> Option<usize> {
        self.line.get()
    }

    /// Starts a row drag from `item`.
    pub fn begin(&self, app: &App, item: usize) {
        let table = app.w.table;
        let mut selected = controls::selected_rows(table);
        if !selected.contains(&item) {
            controls::focus_row(table, item);
            selected = vec![item];
        }
        *self.rows.borrow_mut() = selected;
        self.source.set(Source::Rows);
        app.frame.window.capture();
        app.frame.window.set_timer(SCROLL_TIMER, SCROLL_EVERY_MS);
    }

    /// The pointer moved to the main window's client point `(x, y)`.
    pub fn moved(&self, app: &App, x: i32, y: i32) {
        let (sx, sy) = app.frame.window.to_screen(x, y);
        self.over(app, sx, sy);
    }

    /// The button was released at the main window's client point `(x, y)`:
    /// the rows move to the drop line.
    pub fn finish(&self, app: &App, x: i32, y: i32) {
        self.moved(app, x, y);
        let to = self.line.get();
        let moving = std::mem::take(&mut *self.rows.borrow_mut());
        self.stop(app);
        if let Some(to) = to {
            app.frame.shell.with("drag-rows", |c| c.drag(&moving, to));
        }
    }

    /// Ends the drag with no move.
    pub fn cancel(&self, app: &App) {
        self.rows.borrow_mut().clear();
        self.stop(app);
    }

    fn stop(&self, app: &App) {
        let was = self.source.replace(Source::None);
        app.frame.window.kill_timer(SCROLL_TIMER);
        if was == Source::Rows {
            rows::release_capture();
        }
        self.show(app, None);
    }

    /// A drag is over the screen point `(x, y)`: the line moves to the drop
    /// position there, or goes while the point is outside the table.
    fn over(&self, app: &App, x: i32, y: i32) {
        let table = app.w.table;
        let (tx, ty) = table.from_screen(x, y);
        self.pointer.set(ty);
        let (w, h) = table.client_size();
        let inside = (0..w).contains(&tx) && (0..h).contains(&ty);
        self.show(app, inside.then(|| rows::drop_index(table, ty)));
    }

    fn show(&self, app: &App, line: Option<usize>) {
        if self.line.replace(line) != line {
            app.w.table.invalidate();
        }
    }

    /// Scrolls the rows while the pointer is near an edge.
    pub fn scroll_tick(&self, app: &App) {
        if self.source.get() == Source::None {
            app.frame.window.kill_timer(SCROLL_TIMER);
            return;
        }
        let table = app.w.table;
        let dpi = i32::try_from(table.dpi()).unwrap_or(96);
        let edge = EDGE.saturating_mul(dpi) / 96;
        let header = controls::header(table).window_rect().h;
        let (_, h) = table.client_size();
        let y = self.pointer.get();
        let step = app.frame.ui.borrow().m.line;
        let dy = if y < header.saturating_add(edge) {
            -step
        } else if y > h.saturating_sub(edge) {
            step
        } else {
            return;
        };
        rows::scroll(table, dy);
        self.show(app, Some(rows::drop_index(table, y)));
    }

    /// Draws the drop line after the table painted.
    pub fn draw_line(&self, app: &App, draw: &mut CustomDraw<'_>) {
        let Some(at) = self.line.get() else { return };
        let table = app.w.table;
        let y = rows::line_y(table, at);
        let (w, _) = table.client_size();
        let thick = (i32::try_from(table.dpi()).unwrap_or(96) / 48).max(2);
        draw.fill(
            Rect {
                x: 0,
                y: y.saturating_sub(thick / 2),
                w,
                h: thick,
            },
            ACCENT,
        );
    }
}

/// Draws row `row`'s progress bar along the bottom of its Progress cell,
/// below the percent the list drew.
pub fn draw_progress(app: &App, draw: &mut CustomDraw<'_>, row: usize) {
    let Some((done, total)) = app.rows.borrow().get(row).and_then(|r| r.progress) else {
        return;
    };
    let Some(cell) = rows::cell_rect(draw.control(), row, PROGRESS) else {
        return;
    };
    let h = (cell.h / 6).max(2);
    let track = Rect {
        x: cell.x.saturating_add(4),
        y: cell
            .y
            .saturating_add(cell.h)
            .saturating_sub(h)
            .saturating_sub(2),
        w: cell.w.saturating_sub(8).max(0),
        h,
    };
    let filled = if total == 0 {
        0
    } else {
        let part =
            u128::from(done.min(total)) * u128::from(track.w.unsigned_abs()) / u128::from(total);
        i32::try_from(part).unwrap_or(track.w)
    };
    draw.fill(track, app.frame.current.palette().dim_text());
    draw.fill(Rect { w: filled, ..track }, ACCENT);
}

/// The table's drop target: files and folders queue at the drop line.
pub struct FileDrop(Weak<App>);

impl DropHandler for FileDrop {
    fn over(&self, x: i32, y: i32) -> bool {
        let Some(app) = self.0.upgrade() else {
            return false;
        };
        let can_add = app
            .frame
            .states()
            .iter()
            .any(|(id, state, _)| *id == CommandId::AddFiles && state.is_ok());
        if !can_add {
            if app.drag.source.get() == Source::Files {
                app.drag.stop(&app);
            }
            return false;
        }
        if app.drag.source.replace(Source::Files) == Source::None {
            app.frame.window.set_timer(SCROLL_TIMER, SCROLL_EVERY_MS);
        }
        app.drag.over(&app, x, y);
        true
    }

    fn leave(&self) {
        if let Some(app) = self.0.upgrade()
            && app.drag.source.get() == Source::Files
        {
            app.drag.stop(&app);
        }
    }

    fn dropped(&self, paths: Vec<PathBuf>, x: i32, y: i32) {
        let Some(app) = self.0.upgrade() else { return };
        let (_, ty) = app.w.table.from_screen(x, y);
        let at = rows::drop_index(app.w.table, ty);
        app.frame
            .shell
            .with("drop-files", |c| c.add_paths(paths, Some(at)));
    }
}

/// The key field's drop target: the first file dropped is the key file.
pub struct KeyDrop(Weak<App>);

impl DropHandler for KeyDrop {
    fn over(&self, _x: i32, _y: i32) -> bool {
        self.0.upgrade().is_some_and(|app| app.w.key.enabled())
    }

    fn leave(&self) {}

    fn dropped(&self, paths: Vec<PathBuf>, _x: i32, _y: i32) {
        let Some(app) = self.0.upgrade() else { return };
        let Some(path) = paths.into_iter().next() else {
            return;
        };
        app.frame
            .shell
            .with("drop-key", |c| c.set_key_file(Some(path)));
    }
}

/// The windows that take drops: the table and the key field.
pub fn target_windows(app: &App) -> [Hwnd; 2] {
    [app.w.table, app.w.key]
}

/// Each drop target window with its handler.
pub fn targets(app: &Rc<App>) -> Vec<(Hwnd, Rc<dyn DropHandler>)> {
    let weak = Rc::downgrade(app);
    let [table, key] = target_windows(app);
    vec![
        (table, Rc::new(FileDrop(weak.clone()))),
        (key, Rc::new(KeyDrop(weak))),
    ]
}
