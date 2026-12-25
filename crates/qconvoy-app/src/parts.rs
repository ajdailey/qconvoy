//! Part timing inside a UI task.
//!
//! [`begin`] opens a record on the calling thread and [`mark`] ends the part
//! running since the previous mark. When the guard drops, the record's line
//! `parts of <task>: <part> <ms>, ..., rest <ms>; total <ms> ms` goes to
//! [`recent`] and to the log: INFO when the task passed [`BUDGET`], else
//! DEBUG. A line past the budget also goes to [`slow`], which later lines do
//! not evict. A task with no mark records nothing; a mark with no record
//! open, and a `begin` inside an open record, do nothing.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use log::{debug, info};

use crate::watchdog::BUDGET;
use crate::watchdog::record::{self, Kind, Mark};

/// Lines [`recent`] keeps.
pub const RECENT_LINES: usize = 256;

/// Lines [`slow`] keeps; it drops the newest past this.
pub const SLOW_LINES: usize = 64;

struct Record {
    task: &'static str,
    start: Instant,
    last: Instant,
    parts: Vec<(&'static str, Duration)>,
}

thread_local! {
    static OPEN: RefCell<Option<Record>> = const { RefCell::new(None) };
}

static RECENT: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
static SLOW: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Closes the record [`begin`] opened, if it opened one.
pub struct Timed(bool);

/// Opens a record for `task` on this thread until the guard drops.
pub fn begin(task: &'static str) -> Timed {
    let opened = OPEN.try_with(|o| {
        let Ok(mut o) = o.try_borrow_mut() else {
            return false;
        };
        if o.is_some() {
            return false;
        }
        let now = Instant::now();
        *o = Some(Record {
            task,
            start: now,
            last: now,
            parts: Vec::new(),
        });
        true
    });
    Timed(opened.unwrap_or(false))
}

/// Ends the part running since the previous mark under `part`.
pub fn mark(part: &'static str) {
    let _ = OPEN.try_with(|o| {
        if let Ok(mut o) = o.try_borrow_mut()
            && let Some(r) = o.as_mut()
        {
            let now = Instant::now();
            r.parts.push((part, now.saturating_duration_since(r.last)));
            r.last = now;
        }
    });
}

/// The last [`RECENT_LINES`] lines, oldest first.
pub fn recent() -> Vec<String> {
    let lines = RECENT.lock().unwrap_or_else(PoisonError::into_inner);
    lines.iter().cloned().collect()
}

/// The first [`SLOW_LINES`] lines of tasks past [`BUDGET`], oldest first.
pub fn slow() -> Vec<String> {
    SLOW.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// The lines a display-test run prints at its end for
/// `scripts/repeat-gui.sh`: [`recent`], each [`slow`] line `recent` no longer
/// holds, then each task stall of the watchdog record behind `stall: `.
pub fn report() -> Vec<String> {
    let mut lines = recent();
    for line in slow() {
        if !lines.contains(&line) {
            lines.push(line);
        }
    }
    for line in record::since(&Mark::default(), Kind::Task) {
        lines.push(format!("stall: {line}"));
    }
    lines
}

fn ms(d: Duration) -> String {
    let tenths = d.as_micros() / 100;
    format!("{}.{}", tenths / 10, tenths % 10)
}

impl Drop for Timed {
    fn drop(&mut self) {
        if !self.0 {
            return;
        }
        let taken = OPEN.try_with(|o| o.try_borrow_mut().ok().and_then(|mut o| o.take()));
        let Some(r) = taken.ok().flatten() else {
            return;
        };
        if r.parts.is_empty() {
            return;
        }
        let end = Instant::now();
        let total = end.saturating_duration_since(r.start);
        let mut parts: Vec<String> = r
            .parts
            .iter()
            .map(|(p, d)| format!("{p} {}", ms(*d)))
            .collect();
        parts.push(format!(
            "rest {}",
            ms(end.saturating_duration_since(r.last))
        ));
        let line = format!(
            "parts of {}: {}; total {} ms",
            r.task,
            parts.join(", "),
            ms(total)
        );
        if total > BUDGET {
            info!("{line}");
            let mut slow = SLOW.lock().unwrap_or_else(PoisonError::into_inner);
            if slow.len() < SLOW_LINES {
                slow.push(line.clone());
            }
        } else {
            debug!("{line}");
        }
        let mut lines = RECENT.lock().unwrap_or_else(PoisonError::into_inner);
        if lines.len() >= RECENT_LINES {
            lines.pop_front();
        }
        lines.push_back(line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_lists_its_parts_in_order_and_ignores_a_nested_begin() {
        {
            let _t = begin("parts-test");
            mark("one");
            {
                let _inner = begin("inner");
                mark("two");
            }
            mark("three");
        }
        mark("outside");
        let line = recent()
            .into_iter()
            .rfind(|l| l.starts_with("parts of parts-test:"))
            .unwrap();
        assert!(
            line.contains(": one ") && line.contains(", two ") && line.contains(", three "),
            "{line}"
        );
        assert!(line.contains(", rest ") && line.ends_with(" ms"), "{line}");
        assert!(
            !line.contains("outside") && !line.contains("inner"),
            "{line}"
        );
    }

    #[test]
    fn only_a_task_past_the_budget_goes_to_slow() {
        {
            let _t = begin("parts-slow");
            // The task's own length, not a wait for an event.
            std::thread::sleep(BUDGET + Duration::from_millis(5));
            mark("wait");
        }
        {
            let _t = begin("parts-quick");
            mark("one");
        }
        let slow = slow();
        assert!(
            slow.iter()
                .any(|l| l.starts_with("parts of parts-slow: wait "))
        );
        assert!(!slow.iter().any(|l| l.contains("parts-quick")));
    }

    #[test]
    fn the_report_keeps_a_slow_line_the_ring_evicted_once() {
        {
            let _t = begin("parts-evicted");
            // The task's own length, not a wait for an event.
            std::thread::sleep(BUDGET + Duration::from_millis(5));
            mark("wait");
        }
        for _ in 0..RECENT_LINES {
            let _t = begin("parts-filler");
            mark("one");
        }
        assert!(!recent().iter().any(|l| l.contains("parts-evicted")));
        let report = report();
        let found = report
            .iter()
            .filter(|l| l.starts_with("parts of parts-evicted: wait "));
        assert_eq!(found.count(), 1, "{report:#?}");
    }

    #[test]
    fn a_task_with_no_mark_records_nothing() {
        drop(begin("parts-empty"));
        assert!(!recent().iter().any(|l| l.contains("parts-empty")));
    }

    #[test]
    fn ms_has_one_decimal() {
        assert_eq!(ms(Duration::from_micros(12_345)), "12.3");
        assert_eq!(ms(Duration::from_micros(80)), "0.0");
    }
}
