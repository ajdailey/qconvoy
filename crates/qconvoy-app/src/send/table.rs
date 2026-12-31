//! The Send table: rows in send order, their states and the selection.
//!
//! Table order is send order: each free session takes the topmost Queued
//! row. A move changes the order only; a row in transfer keeps its transfer.

use std::ops::Range;
use std::path::PathBuf;

use qconvoy_core::sender::Item;

use super::change::Rows;
use super::{change, moves};

/// A row's stable id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RowId(pub u64);

/// Where a row's file comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// A file the operator added.
    File,
    /// Text from the Text tab, written to this file in the settings
    /// directory and removed when the row leaves the table.
    Text(PathBuf),
}

/// A row's transfer state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowState {
    /// Waiting for a session.
    Queued,
    /// A session took the row and is connecting.
    Connecting,
    /// Chunks are going out.
    Sending {
        /// Bytes confirmed or sent, the resumed prefix included.
        done: u64,
    },
    /// Every chunk is out; waiting for the receiver's outcome.
    AwaitingAck,
    /// Landed under this name.
    Landed {
        /// Landed name, escaped.
        name: String,
        /// True when an earlier attempt landed it.
        earlier: bool,
    },
    /// Failed for this reason.
    Failed(String),
    /// Canceled before the digest.
    Canceled,
    /// The digest was sent and no outcome arrived.
    Unknown(String),
}

impl RowState {
    /// True while a session holds the row.
    pub fn in_transfer(&self) -> bool {
        matches!(
            self,
            RowState::Connecting | RowState::Sending { .. } | RowState::AwaitingAck
        )
    }
}

/// One row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// Stable id.
    pub id: RowId,
    /// The file and its identity.
    pub item: Item,
    /// File size when added.
    pub size: u64,
    /// File or Text tab.
    pub source: Source,
    /// Transfer state.
    pub state: RowState,
    /// The last retry reason, cleared when the row starts again.
    pub note: Option<String>,
}

/// The rows and the selection.
#[derive(Debug, Default)]
pub struct Table {
    rows: Rows<Row>,
    /// Selected indices, ascending.
    selected: Vec<usize>,
    next: u64,
}

impl Table {
    /// Rows in send order.
    pub fn rows(&self) -> &[Box<Row>] {
        &self.rows
    }

    /// The row `id` and its index.
    pub fn find(&self, id: RowId) -> Option<(usize, &Row)> {
        let mut rows = self.rows.iter().map(Box::as_ref).enumerate();
        rows.find(|(_, r)| r.id == id)
    }

    /// The row `id`, mutable.
    pub fn get_mut(&mut self, id: RowId) -> Option<(usize, &mut Row)> {
        let mut rows = self.rows.iter_mut().map(Box::as_mut).enumerate();
        rows.find(|(_, r)| r.id == id)
    }

    /// Inserts Queued rows at `at` (clamped to the end) and returns the
    /// index of the first.
    pub fn insert(&mut self, at: usize, items: Vec<(Item, u64, Source)>) -> usize {
        let at = at.min(self.rows.len());
        let count = items.len();
        let rows: Rows<Row> = items
            .into_iter()
            .map(|(item, size, source)| {
                self.next = self.next.wrapping_add(1);
                Box::new(Row {
                    id: RowId(self.next),
                    item,
                    size,
                    source,
                    state: RowState::Queued,
                    note: None,
                })
            })
            .collect();
        self.rows.splice(at..at, rows);
        for i in self.selected.iter_mut().filter(|i| **i >= at) {
            *i = i.saturating_add(count);
        }
        at
    }

    /// Removes the rows at `indices` and returns them with the removed
    /// index ranges, ascending. The rows are compacted in place from the
    /// first removed row, so a removal near the end moves only the rows
    /// after it and allocates no second table.
    pub fn remove(&mut self, indices: &[usize]) -> (Rows<Row>, Vec<Range<usize>>) {
        let n = self.rows.len();
        // Every row, as Remove of a full selection passes it.
        if n > 0 && indices.len() == n && indices.iter().zip(0..).all(|(i, k)| *i == k) {
            return self.take_all();
        }
        let mut out: Vec<usize> = indices.iter().copied().filter(|i| *i < n).collect();
        out.sort_unstable();
        out.dedup();
        let ranges = change::runs(&out);
        if out.len() == n {
            self.selected.clear();
            return (std::mem::take(&mut self.rows), ranges);
        }
        let first = out.first().copied().unwrap_or(n);
        let mut hits = out.iter().peekable();
        let mut i = first;
        let gone = self
            .rows
            .extract_if(first.., |_| {
                let hit = hits.next_if_eq(&&i).is_some();
                i = i.saturating_add(1);
                hit
            })
            .collect();
        // A kept selected row moves up by the removed rows before it.
        let mut before = 0usize;
        let mut hits = out.iter().peekable();
        self.selected.retain_mut(|s| {
            while hits.next_if(|h| **h < *s).is_some() {
                before = before.saturating_add(1);
            }
            if hits.peek() == Some(&&*s) {
                return false;
            }
            *s = s.saturating_sub(before);
            true
        });
        (gone, ranges)
    }

    /// Removes the selected rows not in transfer, as [`Self::remove`] does.
    /// A selection of every row with none in transfer takes the whole table
    /// without building an index list.
    pub fn remove_free_selected(&mut self) -> (Rows<Row>, Vec<Range<usize>>) {
        let n = self.rows.len();
        if n > 0 && self.selected.len() == n && !self.rows.iter().any(|r| r.state.in_transfer()) {
            return self.take_all();
        }
        let free: Vec<usize> = self
            .selected
            .iter()
            .copied()
            .filter(|i| self.rows.get(*i).is_some_and(|r| !r.state.in_transfer()))
            .collect();
        self.remove(&free)
    }

    fn take_all(&mut self) -> (Rows<Row>, Vec<Range<usize>>) {
        let n = self.rows.len();
        self.selected.clear();
        (
            std::mem::take(&mut self.rows),
            std::iter::once(0..n).collect(),
        )
    }

    /// Selects the rows at `indices`; indices past the end are ignored.
    pub fn select(&mut self, indices: &[usize]) {
        let n = self.rows.len();
        let mut sel: Vec<usize> = indices.iter().copied().filter(|i| *i < n).collect();
        sel.sort_unstable();
        sel.dedup();
        self.selected = sel;
    }

    /// Selected indices, ascending.
    pub fn selected(&self) -> &[usize] {
        &self.selected
    }

    /// The selected rows in order.
    pub fn selected_rows(&self) -> impl Iterator<Item = &Row> {
        self.selected
            .iter()
            .filter_map(|i| self.rows.get(*i).map(Box::as_ref))
    }

    /// True when the selection is the top block of rows.
    pub fn at_top(&self) -> bool {
        self.selected
            .last()
            .is_none_or(|last| last.saturating_add(1) == self.selected.len())
    }

    /// True when the selection is the bottom block of rows.
    pub fn at_bottom(&self) -> bool {
        self.selected
            .first()
            .is_none_or(|first| first.saturating_add(self.selected.len()) == self.rows.len())
    }

    /// Moves each selected row up one place, past unselected rows only, and
    /// returns the new order as ranges of indices before the move; empty
    /// when nothing moved.
    pub fn move_up(&mut self) -> Vec<Range<usize>> {
        moves::up(&mut self.rows, &mut self.selected)
    }

    /// Moves each selected row down one place, past unselected rows only.
    pub fn move_down(&mut self) -> Vec<Range<usize>> {
        moves::down(&mut self.rows, &mut self.selected)
    }

    /// Moves the selected rows to the top, keeping their order.
    pub fn move_to_top(&mut self) -> Vec<Range<usize>> {
        let moving = std::mem::take(&mut self.selected);
        moves::gather(&mut self.rows, &mut self.selected, &moving, 0)
    }

    /// Moves the selected rows to the bottom, keeping their order.
    pub fn move_to_bottom(&mut self) -> Vec<Range<usize>> {
        let moving = std::mem::take(&mut self.selected);
        moves::gather(&mut self.rows, &mut self.selected, &moving, usize::MAX)
    }

    /// Moves the rows at `indices` to the drop line before the row at `to`
    /// (`to` past the end drops at the end), keeping their order; they
    /// become the selection.
    pub fn drag(&mut self, indices: &[usize], to: usize) -> Vec<Range<usize>> {
        let n = self.rows.len();
        let mut moving: Vec<usize> = indices.iter().copied().filter(|i| *i < n).collect();
        moving.sort_unstable();
        moving.dedup();
        if moving.is_empty() {
            return Vec::new();
        }
        moves::gather(&mut self.rows, &mut self.selected, &moving, to)
    }

    /// Ids of Queued rows in send order.
    pub fn queued(&self) -> Vec<RowId> {
        self.rows
            .iter()
            .filter(|r| r.state == RowState::Queued)
            .map(|r| r.id)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::item;

    fn table(n: usize) -> Table {
        let mut t = Table::default();
        t.insert(
            0,
            (0..n)
                .map(|i| (item(&format!("f{i}")), 1, Source::File))
                .collect(),
        );
        t
    }

    fn order(t: &Table) -> Vec<u64> {
        t.rows().iter().map(|r| r.id.0).collect()
    }

    #[test]
    fn single_row_moves() {
        let mut t = table(4);
        t.select(&[0]);
        assert!(t.at_top());
        t.move_up();
        assert_eq!(order(&t), [1, 2, 3, 4]);
        t.move_down();
        assert_eq!(order(&t), [2, 1, 3, 4]);
        t.move_to_bottom();
        assert_eq!(order(&t), [2, 3, 4, 1]);
        assert!(t.at_bottom());
        t.move_down();
        assert_eq!(order(&t), [2, 3, 4, 1]);
        t.move_to_top();
        assert_eq!((order(&t), t.selected()), (vec![1, 2, 3, 4], &[0][..]));
    }

    #[test]
    fn a_split_selection_moves_as_a_set() {
        let mut t = table(5);
        t.select(&[1, 3]);
        t.move_up();
        assert_eq!(order(&t), [2, 1, 4, 3, 5]);
        t.move_up();
        // Row 2 is at the top; row 4 still moves up past row 1.
        assert_eq!(order(&t), [2, 4, 1, 3, 5]);
        assert!(t.at_top());
        t.move_to_bottom();
        assert_eq!(order(&t), [1, 3, 5, 2, 4]);
        assert_eq!(t.selected(), [3, 4]);
        t.select(&[0, 4]);
        t.move_down();
        assert_eq!(order(&t), [3, 1, 5, 2, 4]);
        assert!(!t.at_bottom());
    }

    #[test]
    fn a_drag_lands_at_the_drop_line() {
        let mut t = table(5);
        t.drag(&[0, 1], 4);
        assert_eq!(order(&t), [3, 4, 1, 2, 5]);
        assert_eq!(t.selected(), [2, 3]);
        t.drag(&[4], 0);
        assert_eq!(order(&t), [5, 3, 4, 1, 2]);
        t.drag(&[1], 99);
        assert_eq!(order(&t), [5, 4, 1, 2, 3]);
        t.drag(&[2], 2);
        assert_eq!(order(&t), [5, 4, 1, 2, 3]);
        t.drag(&[2], 3);
        assert_eq!(
            order(&t),
            [5, 4, 1, 2, 3],
            "a drop line just below the row is no move"
        );
        t.drag(&[9], 0);
        assert_eq!(t.rows().len(), 5);
    }

    #[test]
    fn rows_in_transfer_move_and_keep_their_state() {
        let mut t = table(3);
        t.get_mut(RowId(3)).unwrap().1.state = RowState::Sending { done: 7 };
        t.select(&[2]);
        t.move_to_top();
        assert_eq!(order(&t), [3, 1, 2]);
        assert_eq!(t.rows()[0].state, RowState::Sending { done: 7 });
        assert_eq!(t.queued(), [RowId(1), RowId(2)]);
    }

    type Move = fn(&mut Table) -> Vec<Range<usize>>;

    #[test]
    fn each_change_applied_to_a_copy_gives_the_table_order() {
        let mut t = table(12);
        let mut copy = order(&t);
        let selections: [&[usize]; 5] = [&[0], &[11], &[1, 2, 7], &[0, 3, 4, 10, 11], &[]];
        for sel in selections {
            let ops: [Move; 4] = [
                Table::move_up,
                Table::move_down,
                Table::move_to_top,
                Table::move_to_bottom,
            ];
            for op in ops {
                t.select(sel);
                let ids: Vec<u64> = t.selected().iter().map(|i| copy[*i]).collect();
                change::reorder(&mut copy, &op(&mut t));
                assert_eq!(copy, order(&t));
                let after: Vec<u64> = t.selected().iter().map(|i| copy[*i]).collect();
                assert_eq!(after, ids, "the selection follows its rows");
            }
            let o = t.drag(sel, 5);
            change::reorder(&mut copy, &o);
            assert_eq!(copy, order(&t));
        }
        t.select(&[0, 1, 5, 11]);
        let (gone, ranges) = t.remove(&[11, 0, 5, 1]);
        assert_eq!(ranges, [0..2, 5..6, 11..12]);
        assert_eq!(gone.len(), 4);
        change::remove(&mut copy, &ranges);
        assert_eq!(copy, order(&t));
        assert!(t.selected().is_empty());
        t.select(&[2]);
        assert_eq!(t.insert(1, vec![(item("n"), 1, Source::File)]), 1);
        assert_eq!(t.selected(), [3], "an insert above shifts the selection");
    }

    #[test]
    fn a_remove_keeps_the_other_selected_rows() {
        let mut t = table(8);
        t.select(&[1, 3, 4, 7]);
        let (gone, ranges) = t.remove(&[4, 2, 9, 2]);
        assert_eq!(ranges, [2..3, 4..5]);
        let ids: Vec<u64> = gone.iter().map(|r| r.id.0).collect();
        assert_eq!(ids, [3, 5]);
        assert_eq!(order(&t), [1, 2, 4, 6, 7, 8]);
        assert_eq!(t.selected(), [1, 2, 5], "rows 2, 4 and 8 stay selected");
    }

    #[test]
    fn a_remove_of_every_row_empties_the_table_in_either_order() {
        for indices in [vec![0, 1, 2, 3], vec![3, 1, 0, 2, 1]] {
            let mut t = table(4);
            t.select(&[0, 1, 2, 3]);
            let (gone, ranges) = t.remove(&indices);
            assert_eq!((ranges.len(), ranges.first()), (1, Some(&(0..4))));
            assert_eq!(gone.len(), 4);
            assert!(t.rows().is_empty() && t.selected().is_empty());
        }
    }

    #[test]
    fn remove_free_selected_keeps_rows_in_transfer() {
        let mut t = table(4);
        t.select(&[0, 1, 2, 3]);
        t.rows[2].state = RowState::AwaitingAck;
        let (gone, ranges) = t.remove_free_selected();
        assert_eq!(gone.len(), 3);
        assert_eq!(ranges, [0..2, 3..4]);
        assert_eq!((order(&t), t.selected()), (vec![3], &[0][..]));
        t.rows[0].state = RowState::Queued;
        let (gone, ranges) = t.remove_free_selected();
        assert_eq!(gone.len(), 1);
        assert_eq!(ranges, std::iter::once(0..1).collect::<Vec<_>>());
        assert!(t.rows().is_empty() && t.selected().is_empty());
    }
}
