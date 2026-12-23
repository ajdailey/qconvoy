//! Chunk sizes for an add's UI tasks.
//!
//! [`Pace`] sizes each chunk from a time per row that drops to any faster
//! task's at once and rises by half per slower task. A task's wall time
//! includes the time its thread waited for a CPU, which on a loaded host is
//! many times its own work, so a fast task is the closest measure of the
//! work alone. Sizing from the last task instead shrinks every chunk after
//! a wait, and on a host where most tasks wait the chunks fall to one row.
//! The rise follows the work itself getting slower, which on a loaded host
//! measured up to five times for a stretch of tasks.

use std::time::Duration;

use super::{ADD_CHUNK, ADD_FIRST, ADD_TASK};

/// The chunk size of the add in progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Pace {
    /// The time per row chunks are sized from; `None` before the first
    /// task.
    per_row: Option<Duration>,
    /// The rows the next task inserts.
    next: usize,
}

impl Default for Pace {
    fn default() -> Self {
        Pace {
            per_row: None,
            next: ADD_FIRST,
        }
    }
}

impl Pace {
    /// The rows the next task inserts.
    pub(super) fn next(&self) -> usize {
        self.next
    }

    /// Records a task that inserted `rows` in `took`. The next task inserts
    /// as many rows as fit in [`ADD_TASK`] at the time per row, at least
    /// one, and at most twice `rows` and [`ADD_CHUNK`].
    pub(super) fn after(&mut self, rows: usize, took: Duration) {
        let this = took
            .checked_div(u32::try_from(rows).unwrap_or(u32::MAX))
            .unwrap_or(took);
        let per_row = self.per_row.map_or(this, |p| {
            this.min(p.saturating_add(p.checked_div(2).unwrap_or_default()))
        });
        self.per_row = Some(per_row);
        let fit = ADD_TASK
            .as_nanos()
            .checked_div(per_row.as_nanos())
            .unwrap_or(u128::MAX);
        let most = rows.saturating_mul(2).clamp(1, ADD_CHUNK);
        self.next = usize::try_from(fit).unwrap_or(usize::MAX).clamp(1, most);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(rows: usize, took: Duration) -> Pace {
        let mut p = Pace::default();
        p.after(rows, took);
        p
    }

    #[test]
    fn a_chunk_fits_the_task_time_at_the_time_per_row() {
        assert_eq!(Pace::default().next(), ADD_FIRST);
        assert_eq!(after(100, ADD_TASK * 2).next(), 50, "slower: fewer rows");
        assert_eq!(
            after(100, ADD_TASK / 100).next(),
            200,
            "faster: at most twice"
        );
        assert_eq!(after(1_500, Duration::ZERO).next(), ADD_CHUNK);
        assert_eq!(after(5, Duration::from_secs(10)).next(), 1, "at least one");
        assert_eq!(after(0, Duration::ZERO).next(), 1);
    }

    #[test]
    fn a_slower_task_raises_the_time_per_row_by_half() {
        let mut p = Pace::default();
        p.after(100, ADD_TASK);
        assert_eq!(p.next(), 100);
        p.after(100, ADD_TASK * 10);
        assert_eq!(p.next(), 66, "a wait raises it by half, not tenfold");
        p.after(100, ADD_TASK * 10);
        assert_eq!(p.next(), 44);
        p.after(44, ADD_TASK / 4);
        assert_eq!(p.next(), 88, "a faster task drops it at once");
    }
}
