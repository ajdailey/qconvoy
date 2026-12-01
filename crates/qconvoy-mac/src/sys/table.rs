//! The table every list uses: its own data source and delegate, with Rust
//! callbacks in its ivars. With a drop hook its rows drag within it and
//! files drop on it.

use std::cell::{OnceCell, RefCell};
use std::path::PathBuf;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSCell, NSControl, NSControlTextEditingDelegate, NSDragOperation, NSDraggingInfo,
    NSDraggingSession, NSEvent, NSEventModifierFlags, NSLevelIndicatorCell, NSLevelIndicatorStyle,
    NSMenu, NSPasteboardItem, NSPasteboardWriting, NSResponder, NSTableColumn, NSTableView,
    NSTableViewDataSource, NSTableViewDelegate, NSTableViewDropOperation, NSView,
};
use objc2_foundation::{
    NSArray, NSIndexSet, NSInteger, NSNotification, NSNumber, NSPoint, NSRect, NSString,
};

use super::drop::{file_type, files, row_type};
use super::{key_char, mtm};

/// A key press as the table's callback sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyPress {
    /// The key's character without modifiers (function keys in AppKit's
    /// private-use range).
    pub key: char,
    /// Shift.
    pub shift: bool,
    /// Command.
    pub command: bool,
    /// Option.
    pub option: bool,
    /// Control.
    pub control: bool,
}

impl KeyPress {
    /// The press of `event`, if it has a character.
    pub fn of(event: &NSEvent) -> Option<KeyPress> {
        let key = key_char(event)?;
        let flags = event.modifierFlags();
        Some(KeyPress {
            key,
            shift: flags.contains(NSEventModifierFlags::Shift),
            command: flags.contains(NSEventModifierFlags::Command),
            option: flags.contains(NSEventModifierFlags::Option),
            control: flags.contains(NSEventModifierFlags::Control),
        })
    }
}

/// A cell's tooltip by row and column.
pub type CellTip = dyn Fn(usize, usize) -> Option<String>;

/// A cell's progress by row and column.
pub type CellProgress = dyn Fn(usize, usize) -> Option<f64>;

/// A table's callbacks.
#[derive(Default)]
pub struct TableHooks {
    /// The number of rows.
    pub count: Option<Box<dyn Fn() -> usize>>,
    /// The text of a cell: row, column.
    pub cell: Option<Box<dyn Fn(usize, usize) -> String>>,
    /// The selection changed.
    pub selected: Option<Box<dyn Fn()>>,
    /// A key press; true when taken.
    pub key: Option<Box<dyn Fn(KeyPress) -> bool>>,
    /// The row menu requested from the keyboard or VoiceOver.
    pub menu: Option<Box<dyn Fn()>>,
    /// A double click on a row.
    pub activated: Option<Box<dyn Fn()>>,
    /// The disabled state of a row, drawn dimmed.
    pub dimmed: Option<Box<dyn Fn(usize) -> bool>>,
    /// A cell's tooltip: row, column.
    pub tip: Option<Box<CellTip>>,
    /// A cell's progress from 0 to 1, drawn as a bar; `None` draws its
    /// text: row, column.
    pub progress: Option<Box<CellProgress>>,
    /// A drop before row position `at` (the row count drops at the end);
    /// true when taken. Set, the rows drag within the table and files from
    /// outside drop on it.
    pub drop: Option<Box<dyn Fn(Dropped, usize) -> bool>>,
}

/// What a drop on a table carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dropped {
    /// The table's own rows by index, dragged within it.
    Rows(Vec<usize>),
    /// Files and folders from outside the program.
    Files(Vec<PathBuf>),
}

/// The table's state.
#[derive(Default)]
pub struct TableIvars {
    hooks: RefCell<TableHooks>,
    /// The rows of the drag that started in this table.
    dragged: RefCell<Vec<usize>>,
    /// The progress bar cell, made at the first progress cell.
    level: OnceCell<Retained<NSLevelIndicatorCell>>,
}

/// The column index a table column's identifier names.
fn column_index(column: Option<&NSTableColumn>) -> Option<usize> {
    column?.identifier().to_string().parse().ok()
}

define_class!(
    // SAFETY: NSTableView has no subclassing requirements; no Drop.
    #[unsafe(super(NSTableView, NSControl, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "QConvoyTable"]
    #[ivars = TableIvars]
    /// A table that is its own data source and delegate.
    pub struct Table;

    impl Table {
        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let taken = KeyPress::of(event).is_some_and(|k| self.press(k));
            if !taken {
                // SAFETY: NSTableView's `keyDown:`.
                let _: () = unsafe { msg_send![super(self), keyDown: event] };
            }
        }

        /// A right click selects the row under the pointer first, unless it
        /// is already selected.
        #[unsafe(method_id(menuForEvent:))]
        fn menu_for_event(&self, event: &NSEvent) -> Option<Retained<NSMenu>> {
            let at = self.convertPoint_fromView(event.locationInWindow(), None);
            let row = self.rowAtPoint(at);
            if row >= 0 && !self.isRowSelected(row) {
                let rows = NSIndexSet::indexSetWithIndex(row.unsigned_abs());
                self.selectRowIndexes_byExtendingSelection(&rows, false);
            }
            self.menu()
        }

        #[unsafe(method(accessibilityPerformShowMenu))]
        fn show_menu(&self) -> bool {
            let hooks = self.ivars().hooks.borrow();
            match hooks.menu.as_ref() {
                Some(f) => {
                    f();
                    true
                }
                None => false,
            }
        }

        #[unsafe(method(qconvoyDoubleClick:))]
        fn double_click(&self, _sender: Option<&AnyObject>) {
            if self.clickedRow() >= 0
                && let Some(f) = self.ivars().hooks.borrow().activated.as_ref()
            {
                f();
            }
        }
    }

    // SAFETY: no requirements.
    unsafe impl NSObjectProtocol for Table {}

    // SAFETY: the signatures match the protocol.
    unsafe impl NSTableViewDataSource for Table {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn rows(&self, _table: &NSTableView) -> NSInteger {
            let n = self.ivars().hooks.borrow().count.as_ref().map_or(0, |f| f());
            NSInteger::try_from(n).unwrap_or(NSInteger::MAX)
        }

        #[unsafe(method_id(tableView:objectValueForTableColumn:row:))]
        fn value(
            &self,
            _table: &NSTableView,
            column: Option<&NSTableColumn>,
            row: NSInteger,
        ) -> Option<Retained<AnyObject>> {
            self.value_at(column, row)
        }

        #[unsafe(method_id(tableView:pasteboardWriterForRow:))]
        fn writer(
            &self,
            _table: &NSTableView,
            row: NSInteger,
        ) -> Option<Retained<ProtocolObject<dyn NSPasteboardWriting>>> {
            self.writer_at(row)
        }

        #[unsafe(method(tableView:draggingSession:willBeginAtPoint:forRowIndexes:))]
        fn drag_began(
            &self,
            _table: &NSTableView,
            _session: &NSDraggingSession,
            _at: NSPoint,
            rows: &NSIndexSet,
        ) {
            *self.ivars().dragged.borrow_mut() = indexes(rows);
        }

        #[unsafe(method(tableView:draggingSession:endedAtPoint:operation:))]
        fn drag_ended(
            &self,
            _table: &NSTableView,
            _session: &NSDraggingSession,
            _at: NSPoint,
            _operation: NSDragOperation,
        ) {
            self.ivars().dragged.borrow_mut().clear();
        }

        /// Every drop lands between rows, where AppKit draws its line.
        #[unsafe(method(tableView:validateDrop:proposedRow:proposedDropOperation:))]
        fn validate_drop(
            &self,
            _table: &NSTableView,
            info: &ProtocolObject<dyn NSDraggingInfo>,
            row: NSInteger,
            operation: NSTableViewDropOperation,
        ) -> NSDragOperation {
            if self.ivars().hooks.borrow().drop.is_none() {
                return NSDragOperation::None;
            }
            if operation == NSTableViewDropOperation::On {
                self.setDropRow_dropOperation(row, NSTableViewDropOperation::Above);
            }
            if self.dragged_here(info) {
                NSDragOperation::Move
            } else if files(&info.draggingPasteboard()).is_empty() {
                NSDragOperation::None
            } else {
                NSDragOperation::Copy
            }
        }

        #[unsafe(method(tableView:acceptDrop:row:dropOperation:))]
        fn accept_drop(
            &self,
            _table: &NSTableView,
            info: &ProtocolObject<dyn NSDraggingInfo>,
            row: NSInteger,
            _operation: NSTableViewDropOperation,
        ) -> bool {
            let what = if self.dragged_here(info) {
                Dropped::Rows(self.ivars().dragged.take())
            } else {
                Dropped::Files(files(&info.draggingPasteboard()))
            };
            self.dropped(what, usize::try_from(row).unwrap_or(0))
        }
    }

    // SAFETY: no requirements; the table edits no text.
    unsafe impl NSControlTextEditingDelegate for Table {}

    // SAFETY: the signatures match the protocol.
    unsafe impl NSTableViewDelegate for Table {
        #[unsafe(method(tableViewSelectionDidChange:))]
        fn selection_changed(&self, _note: &NSNotification) {
            if let Some(f) = self.ivars().hooks.borrow().selected.as_ref() {
                f();
            }
        }

        #[unsafe(method_id(tableView:toolTipForCell:rect:tableColumn:row:mouseLocation:))]
        fn tool_tip(
            &self,
            _table: &NSTableView,
            _cell: &AnyObject,
            _rect: *mut NSRect,
            column: Option<&NSTableColumn>,
            row: NSInteger,
            _at: NSPoint,
        ) -> Option<Retained<NSString>> {
            self.tip_at(column, row)
        }

        /// A progress cell draws as a bar, every other cell as its
        /// column's text cell.
        #[unsafe(method_id(tableView:dataCellForTableColumn:row:))]
        fn data_cell(
            &self,
            _table: &NSTableView,
            column: Option<&NSTableColumn>,
            row: NSInteger,
        ) -> Option<Retained<NSCell>> {
            self.cell_at(column, row)
        }

        #[unsafe(method(tableView:willDisplayCell:forTableColumn:row:))]
        fn will_display(
            &self,
            _table: &NSTableView,
            cell: &AnyObject,
            _column: Option<&NSTableColumn>,
            row: NSInteger,
        ) {
            let dim = usize::try_from(row).ok().is_some_and(|r| {
                let hooks = self.ivars().hooks.borrow();
                hooks.dimmed.as_ref().is_some_and(|f| f(r))
            });
            // SAFETY: a cell-based table's cells are NSCells, which answer
            // `setEnabled:`.
            let _: () = unsafe { msg_send![cell, setEnabled: !dim] };
        }
    }
);

impl Table {
    /// An empty table; set its hooks before it shows rows.
    pub fn new() -> Retained<Table> {
        let this = Table::alloc(mtm()).set_ivars(TableIvars::default());
        // SAFETY: NSTableView's `initWithFrame:`.
        let t: Retained<Table> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        // SAFETY: the table is its own data source and delegate, which
        // AppKit keeps unretained and which live as long as it does; the
        // double-click selector is implemented above.
        unsafe {
            let _: () = msg_send![&*t, setDataSource: &*t];
            let _: () = msg_send![&*t, setDelegate: &*t];
            let _: () = msg_send![&*t, setTarget: &*t];
            t.setDoubleAction(Some(objc2::sel!(qconvoyDoubleClick:)));
        }
        t
    }

    /// Runs the key hook on `key` as a key press does; true when taken.
    pub fn press(&self, key: KeyPress) -> bool {
        let hooks = self.ivars().hooks.borrow();
        hooks.key.as_ref().is_some_and(|f| f(key))
    }

    /// Runs the drop hook as a drop before row position `at` does; true
    /// when taken.
    pub fn dropped(&self, what: Dropped, at: usize) -> bool {
        let hooks = self.ivars().hooks.borrow();
        hooks.drop.as_ref().is_some_and(|f| f(what, at))
    }

    /// Sets the hooks. With a drop hook the rows drag within the table
    /// only, and files from outside drop on it.
    pub fn hooks(&self, set: impl FnOnce(&mut TableHooks)) {
        set(&mut self.ivars().hooks.borrow_mut());
        if self.ivars().hooks.borrow().drop.is_some() {
            self.setDraggingSourceOperationMask_forLocal(NSDragOperation::Move, true);
            self.setDraggingSourceOperationMask_forLocal(NSDragOperation::None, false);
            self.registerForDraggedTypes(&NSArray::from_retained_slice(&[row_type(), file_type()]));
        }
    }

    fn progress_at(&self, column: Option<&NSTableColumn>, row: NSInteger) -> Option<f64> {
        let (col, row) = (column_index(column)?, usize::try_from(row).ok()?);
        let hooks = self.ivars().hooks.borrow();
        hooks.progress.as_ref().and_then(|f| f(row, col))
    }

    fn value_at(
        &self,
        column: Option<&NSTableColumn>,
        row: NSInteger,
    ) -> Option<Retained<AnyObject>> {
        if let Some(p) = self.progress_at(column, row) {
            let n = NSNumber::new_f64(p);
            return Some(Retained::into_super(Retained::into_super(
                Retained::into_super(n),
            )));
        }
        let (col, row) = (column_index(column)?, usize::try_from(row).ok()?);
        let text = self
            .ivars()
            .hooks
            .borrow()
            .cell
            .as_ref()
            .map(|f| f(row, col))?;
        Some(Retained::into_super(Retained::into_super(
            NSString::from_str(&text),
        )))
    }

    fn writer_at(
        &self,
        row: NSInteger,
    ) -> Option<Retained<ProtocolObject<dyn NSPasteboardWriting>>> {
        self.ivars().hooks.borrow().drop.as_ref()?;
        let item = NSPasteboardItem::new();
        item.setString_forType(&NSString::from_str(&row.to_string()), &row_type());
        Some(ProtocolObject::from_retained(item))
    }

    fn tip_at(&self, column: Option<&NSTableColumn>, row: NSInteger) -> Option<Retained<NSString>> {
        let (col, row) = (column_index(column)?, usize::try_from(row).ok()?);
        let text = self
            .ivars()
            .hooks
            .borrow()
            .tip
            .as_ref()
            .and_then(|f| f(row, col))?;
        Some(NSString::from_str(&text))
    }

    fn cell_at(&self, column: Option<&NSTableColumn>, row: NSInteger) -> Option<Retained<NSCell>> {
        self.progress_at(column, row)?;
        let level = self.ivars().level.get_or_init(|| {
            let c = NSLevelIndicatorCell::initWithLevelIndicatorStyle(
                NSLevelIndicatorCell::alloc(mtm()),
                NSLevelIndicatorStyle::ContinuousCapacity,
            );
            c.setMinValue(0.0);
            c.setMaxValue(1.0);
            c
        });
        Some(Retained::into_super(Retained::into_super(level.clone())))
    }

    /// True when the drag of `info` started in this table.
    fn dragged_here(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
        info.draggingSource()
            .is_some_and(|s| std::ptr::eq(Retained::as_ptr(&s).cast::<Table>(), self))
    }

    /// The table as an `NSTableView`.
    pub fn table(&self) -> &NSTableView {
        self
    }
}

/// The indexes of `set`, ascending.
pub fn indexes(set: &NSIndexSet) -> Vec<usize> {
    let n = set.count();
    let mut out = vec![0usize; n];
    let Some(buffer) = std::ptr::NonNull::new(out.as_mut_ptr()) else {
        return Vec::new();
    };
    // SAFETY: the buffer holds `n` indexes, the count it is given; a null
    // range reads the whole set.
    let got = unsafe { set.getIndexes_maxCount_inIndexRange(buffer, n, std::ptr::null_mut()) };
    out.truncate(got);
    out
}
