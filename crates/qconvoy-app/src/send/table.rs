//! The Send table: rows in send order, their states and the selection.
//!
//! Table order is send order: each free session takes the topmost Queued
//! row. A move changes the order only; a row in transfer keeps its transfer.

use std::ops::Range;
use std::path::PathBuf;

use qconvoy_core::sender::Item;

use super::change;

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
    rows: Vec<Row>,
    /// Selected indices, ascending.
    selected: Vec<usize>,
    next: u64,
}

impl Table {
    /// Rows in send order.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// The row `id` and its index.
    pub fn find(&self, id: RowId) -> Option<(usize, &Row)> {
        self.rows.iter().enumerate().find(|(_, r)| r.id == id)
    }

    /// The row `id`, mutable.
    pub fn get_mut(&mut self, id: RowId) -> Option<(usize, &mut Row)> {
        self.rows.iter_mut().enumerate().find(|(_, r)| r.id == id)
    }

    /// Inserts Queued rows at `at` (clamped to the end) and returns the
    /// index of the first.
    pub fn insert(&mut self, at: usize, items: Vec<(Item, u64, Source)>) -> usize {
        let at = at.min(self.rows.len());
        let count = items.len();
        let rows: Vec<Row> = items
            .into_iter()
            .map(|(item, size, source)| {
                self.next = self.next.wrapping_add(1);
                Row {
                    id: RowId(self.next),
                    item,
                    size,
                    source,
                    state: RowState::Queued,
                    note: None,
                }
            })
            .collect();
        self.rows.splice(at..at, rows);
        for i in self.selected.iter_mut().filter(|i| **i >= at) {
            *i = i.saturating_add(count);
        }
        at
    }

    /// Removes the rows at `indices` and returns them with the removed
    /// index ranges, ascending.
    pub fn remove(&mut self, indices: &[usize]) -> (Vec<Row>, Vec<Range<usize>>) {
        let mut removing = vec![false; self.rows.len()];
        for i in indices {
            if let Some(r) = removing.get_mut(*i) {
                *r = true;
            }
        }
        let count = removing.iter().filter(|r| **r).count();
        if count == self.rows.len() {
            self.selected.clear();
            let gone = std::mem::take(&mut self.rows);
            return (gone, change::runs(&selected_of(&removing)));
        }
        let flags = self.flags();
        let mut gone = Vec::with_capacity(count);
        let mut kept = Vec::with_capacity(self.rows.len().saturating_sub(count));
        self.selected.clear();
        for ((row, out), on) in std::mem::take(&mut self.rows)
            .into_iter()
            .zip(&removing)
            .zip(flags)
        {
            if *out {
                gone.push(row);
            } else {
                if on {
                    self.selected.push(kept.len());
                }
                kept.push(row);
            }
        }
        self.rows = kept;
        (gone, change::runs(&selected_of(&removing)))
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
        self.selected.iter().filter_map(|i| self.rows.get(*i))
    }

    fn flags(&self) -> Vec<bool> {
        let mut flags = vec![false; self.rows.len()];
        for i in &self.selected {
            if let Some(f) = flags.get_mut(*i) {
                *f = true;
            }
        }
        flags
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
    /// returns the new order (see [`Self::reorder`]).
    pub fn move_up(&mut self) -> Vec<Range<usize>> {
        let mut flags = self.flags();
        let mut order: Vec<usize> = (0..self.rows.len()).collect();
        for i in 1..order.len() {
            let above = i.saturating_sub(1);
            if flags.get(i) == Some(&true) && flags.get(above) == Some(&false) {
                order.swap(above, i);
                flags.swap(above, i);
            }
        }
        self.reorder(&order)
    }

    /// Moves each selected row down one place, past unselected rows only.
    pub fn move_down(&mut self) -> Vec<Range<usize>> {
        let mut flags = self.flags();
        let mut order: Vec<usize> = (0..self.rows.len()).collect();
        for i in (1..order.len()).rev() {
            let above = i.saturating_sub(1);
            if flags.get(above) == Some(&true) && flags.get(i) == Some(&false) {
                order.swap(above, i);
                flags.swap(above, i);
            }
        }
        self.reorder(&order)
    }

    /// Moves the selected rows to the top, keeping their order.
    pub fn move_to_top(&mut self) -> Vec<Range<usize>> {
        let flags = self.flags();
        let (sel, rest): (Vec<usize>, Vec<usize>) =
            (0..self.rows.len()).partition(|i| flags.get(*i) == Some(&true));
        self.reorder(&[sel, rest].concat())
    }

    /// Moves the selected rows to the bottom, keeping their order.
    pub fn move_to_bottom(&mut self) -> Vec<Range<usize>> {
        let flags = self.flags();
        let (sel, rest): (Vec<usize>, Vec<usize>) =
            (0..self.rows.len()).partition(|i| flags.get(*i) == Some(&true));
        self.reorder(&[rest, sel].concat())
    }

    /// Moves the rows at `indices` to the drop line before the row at `to`
    /// (`to` past the end drops at the end), keeping their order; they
    /// become the selection.
    pub fn drag(&mut self, indices: &[usize], to: usize) -> Vec<Range<usize>> {
        let n = self.rows.len();
        let mut moving = vec![false; n];
        for i in indices {
            if let Some(m) = moving.get_mut(*i) {
                *m = true;
            }
        }
        let count = moving.iter().filter(|m| **m).count();
        if count == 0 {
            return Vec::new();
        }
        let before = moving.iter().take(to.min(n)).filter(|m| **m).count();
        let (moved, mut rest): (Vec<usize>, Vec<usize>) =
            (0..n).partition(|i| moving.get(*i) == Some(&true));
        let at = to
            .min(rest.len().saturating_add(before))
            .saturating_sub(before)
            .min(rest.len());
        self.selected = moving
            .iter()
            .enumerate()
            .filter_map(|(i, m)| m.then_some(i))
            .collect();
        rest.splice(at..at, moved);
        self.reorder(&rest)
    }

    /// Puts the rows in `order` (the old index of each new position, a
    /// permutation) with their selection, and returns that order as ranges
    /// of old indices; empty when nothing moved.
    fn reorder(&mut self, order: &[usize]) -> Vec<Range<usize>> {
        if order.iter().enumerate().all(|(i, o)| i == *o) {
            return Vec::new();
        }
        let flags = self.flags();
        let mut old: Vec<Option<Row>> = std::mem::take(&mut self.rows)
            .into_iter()
            .map(Some)
            .collect();
        self.rows = order
            .iter()
            .filter_map(|o| old.get_mut(*o).and_then(Option::take))
            .collect();
        self.selected = order
            .iter()
            .enumerate()
            .filter_map(|(i, o)| (flags.get(*o) == Some(&true)).then_some(i))
            .collect();
        change::runs(order)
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

fn selected_of(flags: &[bool]) -> Vec<usize> {
    flags
        .iter()
        .enumerate()
        .filter_map(|(i, f)| f.then_some(i))
        .collect()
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
}
