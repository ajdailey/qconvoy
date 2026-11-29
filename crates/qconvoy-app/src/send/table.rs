//! The Send table: rows in send order, their states and the selection.
//!
//! Table order is send order: each free session takes the topmost Queued
//! row. A move changes the order only; a row in transfer keeps its transfer.

use std::collections::BTreeSet;
use std::path::PathBuf;

use qconvoy_core::sender::Item;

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

/// Rows with their index before a move.
type Numbered = Vec<(usize, Row)>;

/// The rows and the selection.
#[derive(Debug, Default)]
pub struct Table {
    rows: Vec<Row>,
    selected: BTreeSet<RowId>,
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

    /// Inserts Queued rows at `at` (clamped to the end) and returns their ids.
    pub fn insert(&mut self, at: usize, items: Vec<(Item, u64, Source)>) -> Vec<RowId> {
        let at = at.min(self.rows.len());
        let mut ids = Vec::with_capacity(items.len());
        let rows: Vec<Row> = items
            .into_iter()
            .map(|(item, size, source)| {
                self.next = self.next.wrapping_add(1);
                let id = RowId(self.next);
                ids.push(id);
                Row {
                    id,
                    item,
                    size,
                    source,
                    state: RowState::Queued,
                    note: None,
                }
            })
            .collect();
        self.rows.splice(at..at, rows);
        ids
    }

    /// Removes the rows `ids` and returns them.
    pub fn remove(&mut self, ids: &BTreeSet<RowId>) -> Vec<Row> {
        let (gone, kept) = std::mem::take(&mut self.rows)
            .into_iter()
            .partition(|r| ids.contains(&r.id));
        self.rows = kept;
        self.selected.retain(|id| !ids.contains(id));
        gone
    }

    /// Selects the rows at `indices`; indices past the end are ignored.
    pub fn select(&mut self, indices: &[usize]) {
        self.selected = indices
            .iter()
            .filter_map(|i| self.rows.get(*i).map(|r| r.id))
            .collect();
    }

    /// Selected ids.
    pub fn selected(&self) -> &BTreeSet<RowId> {
        &self.selected
    }

    /// Selected indices in order.
    pub fn selected_indices(&self) -> Vec<usize> {
        self.flags()
            .iter()
            .enumerate()
            .filter_map(|(i, s)| s.then_some(i))
            .collect()
    }

    fn flags(&self) -> Vec<bool> {
        self.rows
            .iter()
            .map(|r| self.selected.contains(&r.id))
            .collect()
    }

    /// True when the selection is the top block of rows.
    pub fn at_top(&self) -> bool {
        let flags = self.flags();
        flags.iter().skip_while(|s| **s).all(|s| !s)
    }

    /// True when the selection is the bottom block of rows.
    pub fn at_bottom(&self) -> bool {
        let flags = self.flags();
        flags.iter().rev().skip_while(|s| **s).all(|s| !s)
    }

    /// Moves each selected row up one place, past unselected rows only.
    pub fn move_up(&mut self) {
        let mut flags = self.flags();
        for i in 1..self.rows.len() {
            let below = i.saturating_sub(1);
            if flags.get(i) == Some(&true) && flags.get(below) == Some(&false) {
                self.rows.swap(below, i);
                flags.swap(below, i);
            }
        }
    }

    /// Moves each selected row down one place, past unselected rows only.
    pub fn move_down(&mut self) {
        let mut flags = self.flags();
        for i in (1..self.rows.len()).rev() {
            let above = i.saturating_sub(1);
            if flags.get(above) == Some(&true) && flags.get(i) == Some(&false) {
                self.rows.swap(above, i);
                flags.swap(above, i);
            }
        }
    }

    /// Moves the selected rows to the top, keeping their order.
    pub fn move_to_top(&mut self) {
        let (sel, rest): (Vec<Row>, Vec<Row>) = std::mem::take(&mut self.rows)
            .into_iter()
            .partition(|r| self.selected.contains(&r.id));
        self.rows = sel.into_iter().chain(rest).collect();
    }

    /// Moves the selected rows to the bottom, keeping their order.
    pub fn move_to_bottom(&mut self) {
        let (sel, rest): (Vec<Row>, Vec<Row>) = std::mem::take(&mut self.rows)
            .into_iter()
            .partition(|r| self.selected.contains(&r.id));
        self.rows = rest.into_iter().chain(sel).collect();
    }

    /// Moves the rows at `indices` to the drop line before the row at `to`
    /// (`to` past the end drops at the end), keeping their order; they
    /// become the selection.
    pub fn drag(&mut self, indices: &[usize], to: usize) {
        let moving: BTreeSet<usize> = indices
            .iter()
            .copied()
            .filter(|i| *i < self.rows.len())
            .collect();
        if moving.is_empty() {
            return;
        }
        let before = moving.range(..to.min(self.rows.len())).count();
        let (moved, rest): (Numbered, Numbered) = std::mem::take(&mut self.rows)
            .into_iter()
            .enumerate()
            .partition(|(i, _)| moving.contains(i));
        let mut rows: Vec<Row> = rest.into_iter().map(|(_, r)| r).collect();
        let at = to
            .min(rows.len().saturating_add(before))
            .saturating_sub(before)
            .min(rows.len());
        self.selected = moved.iter().map(|(_, r)| r.id).collect();
        rows.splice(at..at, moved.into_iter().map(|(_, r)| r));
        self.rows = rows;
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
        assert_eq!(
            (order(&t), t.selected_indices()),
            (vec![1, 2, 3, 4], vec![0])
        );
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
        assert_eq!(t.selected_indices(), [3, 4]);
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
        assert_eq!(t.selected_indices(), [2, 3]);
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
}
