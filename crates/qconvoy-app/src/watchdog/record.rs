//! Every stall the watchdog logged in this process, for display tests.
//!
//! The log ring keeps the last 500 lines, so a stall line read back from it
//! is evicted by later lines, and a ring length taken before a case stops
//! growing once the ring is full. This record counts each stall of each
//! [`Kind`] and keeps its WARN text, up to [`KEPT`] lines per kind; a test
//! takes a [`Mark`] and reads [`since`] it.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Stall lines kept per kind; a stall past them is still counted.
pub const KEPT: usize = 256;

/// What stalled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A UI task ran past the budget (`UI task ... took`).
    Task,
    /// A probe went late (`UI loop has not run a probe`).
    Probe,
}

impl Kind {
    fn index(self) -> usize {
        match self {
            Kind::Task => 0,
            Kind::Probe => 1,
        }
    }
}

/// The stall counts at one moment. `Mark::default()` is the process start.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mark([u64; 2]);

impl Mark {
    /// The counts now.
    pub fn now() -> Mark {
        lock().mark()
    }
}

struct Record {
    count: [u64; 2],
    /// Newest [`KEPT`] lines per kind, each with its 1-based number.
    lines: [VecDeque<(u64, String)>; 2],
}

impl Record {
    const fn new() -> Record {
        Record {
            count: [0; 2],
            lines: [VecDeque::new(), VecDeque::new()],
        }
    }

    fn mark(&self) -> Mark {
        Mark(self.count)
    }

    fn add(&mut self, kind: Kind, line: &str) {
        let i = kind.index();
        let (Some(count), Some(lines)) = (self.count.get_mut(i), self.lines.get_mut(i)) else {
            return;
        };
        *count = count.saturating_add(1);
        if lines.len() >= KEPT {
            lines.pop_front();
        }
        lines.push_back((*count, line.to_string()));
    }

    fn since(&self, mark: &Mark, kind: Kind) -> Vec<String> {
        let i = kind.index();
        let from = mark.0.get(i).copied().unwrap_or(0);
        let count = self.count.get(i).copied().unwrap_or(0);
        let mut out: Vec<String> = self
            .lines
            .get(i)
            .into_iter()
            .flatten()
            .filter(|(n, _)| *n > from)
            .map(|(_, l)| l.clone())
            .collect();
        let gone = count
            .saturating_sub(from)
            .saturating_sub(u64::try_from(out.len()).unwrap_or(u64::MAX));
        if gone > 0 {
            out.insert(0, format!("{gone} earlier stalls past the {KEPT} kept"));
        }
        out
    }
}

static RECORD: Mutex<Record> = Mutex::new(Record::new());

fn lock() -> MutexGuard<'static, Record> {
    RECORD.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Counts a stall of `kind` and keeps `line`.
pub(super) fn add(kind: Kind, line: &str) {
    lock().add(kind, line);
}

/// The stalls of `kind` after `mark`, oldest first: empty exactly when none
/// was counted. When more were counted than are kept, the first line names
/// how many are not shown.
pub fn since(mark: &Mark, kind: Kind) -> Vec<String> {
    lock().since(mark, kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stall_after_the_mark_is_listed_and_one_before_it_is_not() {
        let mut r = Record::new();
        r.add(Kind::Task, "before");
        let mark = r.mark();
        r.add(Kind::Probe, "probe");
        r.add(Kind::Task, "after");
        assert_eq!(r.since(&mark, Kind::Task), ["after"]);
        assert_eq!(r.since(&mark, Kind::Probe), ["probe"]);
        assert_eq!(r.since(&Mark::default(), Kind::Task), ["before", "after"]);
        assert!(r.since(&r.mark(), Kind::Task).is_empty());
    }

    #[test]
    fn stalls_past_the_kept_lines_are_still_counted() {
        let mut r = Record::new();
        let mark = r.mark();
        for i in 0..KEPT + 3 {
            r.add(Kind::Task, &format!("stall {i}"));
        }
        let s = r.since(&mark, Kind::Task);
        assert_eq!(s.len(), KEPT + 1);
        assert_eq!(s[0], format!("3 earlier stalls past the {KEPT} kept"));
        assert_eq!(s[1], "stall 3");
        assert_eq!(s[KEPT], format!("stall {}", KEPT + 2));
    }
}
