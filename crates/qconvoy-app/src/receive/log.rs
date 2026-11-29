//! The Received log: the last [`MAX_LOG`] files landed, in memory.

use std::collections::{BTreeSet, VecDeque};
use std::path::PathBuf;

/// The most rows the Received log keeps; the oldest leave first.
pub const MAX_LOG: usize = 10_000;

/// One Received log row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceivedRow {
    /// Stable id.
    pub id: u64,
    /// Landing time in local time, from the frontend's clock seam.
    pub time: String,
    /// Landed name, escaped.
    pub name: String,
    /// The sender's address; empty for a landing finished at start.
    pub from: String,
    /// Size in bytes.
    pub size: u64,
    /// Full path of the landed file.
    pub path: PathBuf,
}

/// The rows and the selection.
#[derive(Debug, Default)]
pub struct ReceivedLog {
    rows: VecDeque<ReceivedRow>,
    selected: BTreeSet<u64>,
    next: u64,
}

impl ReceivedLog {
    /// Appends a row and returns it with the id of the row it evicted.
    pub fn push(
        &mut self,
        time: String,
        name: String,
        from: String,
        size: u64,
        path: PathBuf,
    ) -> (ReceivedRow, Option<u64>) {
        self.next = self.next.wrapping_add(1);
        let row = ReceivedRow {
            id: self.next,
            time,
            name,
            from,
            size,
            path,
        };
        self.rows.push_back(row.clone());
        let evicted = (self.rows.len() > MAX_LOG)
            .then(|| self.rows.pop_front())
            .flatten()
            .map(|r| r.id);
        if let Some(id) = evicted {
            self.selected.remove(&id);
        }
        (row, evicted)
    }

    /// Rows, oldest first.
    pub fn rows(&self) -> &VecDeque<ReceivedRow> {
        &self.rows
    }

    /// Selects the rows `ids`; unknown ids are ignored.
    pub fn select(&mut self, ids: &[u64]) {
        self.selected = ids
            .iter()
            .copied()
            .filter(|id| self.rows.iter().any(|r| r.id == *id))
            .collect();
    }

    /// Selected ids.
    pub fn selected(&self) -> &BTreeSet<u64> {
        &self.selected
    }

    /// The one selected row.
    pub fn single(&self) -> Option<&ReceivedRow> {
        let mut ids = self.selected.iter();
        match (ids.next(), ids.next()) {
            (Some(id), None) => self.rows.iter().find(|r| r.id == *id),
            _ => None,
        }
    }

    /// Removes the selected rows and returns their ids.
    pub fn remove_selected(&mut self) -> Vec<u64> {
        let gone: Vec<u64> = self.selected.iter().copied().collect();
        self.rows.retain(|r| !self.selected.contains(&r.id));
        self.selected.clear();
        gone
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_keeps_the_newest_rows() {
        let mut log = ReceivedLog::default();
        for i in 0..MAX_LOG {
            let (_, evicted) = log.push(
                String::new(),
                format!("f{i}"),
                String::new(),
                1,
                PathBuf::new(),
            );
            assert_eq!(evicted, None);
        }
        log.select(&[1]);
        let (row, evicted) = log.push(
            String::new(),
            "last".into(),
            String::new(),
            1,
            PathBuf::new(),
        );
        assert_eq!((evicted, log.rows().len()), (Some(1), MAX_LOG));
        assert!(log.selected().is_empty());
        log.select(&[row.id, 2]);
        assert_eq!(log.single(), None);
        assert_eq!(log.remove_selected(), vec![2, row.id]);
        assert_eq!(log.rows().len(), MAX_LOG - 2);
    }
}
