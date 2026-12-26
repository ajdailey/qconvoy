//! Coalesced writes of one settings file.
//!
//! [`Flush::publish`] stores the latest snapshot and starts the writer when
//! none runs. The writer waits [`COALESCE`], takes the latest snapshot and
//! writes it, and repeats while snapshots arrive, so a burst of changes
//! writes once. Close cancels the owner token: the wait ends at once and the
//! latest snapshot is written inside the close bound, or the writer is left
//! running and named in the close report.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use qconvoy_core::workers::SpawnError;

use crate::tasks::{Site, Tasks};

/// How long the writer waits for more changes before it writes.
pub const COALESCE: Duration = Duration::from_millis(250);

/// Writes one snapshot; the error text is shown and logged.
pub type Write<T> = Arc<dyn Fn(&T) -> Result<(), String> + Send + Sync>;

struct Slot<T> {
    latest: Option<T>,
    writing: bool,
}

type Shared<T> = Arc<Mutex<Slot<T>>>;

fn lock<T>(slot: &Mutex<Slot<T>>) -> MutexGuard<'_, Slot<T>> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Clears `writing` when the writer panics, so the next publish starts one.
struct Unwound<T>(Shared<T>);

impl<T> Drop for Unwound<T> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            lock(&self.0).writing = false;
        }
    }
}

/// The coalescing writer of one file.
pub struct Flush<T> {
    slot: Shared<T>,
    site: Site,
    write: Write<T>,
    coalesce: Duration,
}

impl<T: Send + 'static> Flush<T> {
    /// A writer started at `site` that writes through `write`.
    pub fn new(site: Site, write: Write<T>) -> Flush<T> {
        Flush {
            slot: Arc::new(Mutex::new(Slot {
                latest: None,
                writing: false,
            })),
            site,
            write,
            coalesce: COALESCE,
        }
    }

    /// Test seam: the writer waits `coalesce` in place of [`COALESCE`].
    #[cfg(test)]
    fn with_coalesce(mut self, coalesce: Duration) -> Flush<T> {
        self.coalesce = coalesce;
        self
    }

    /// Stores `snapshot` over any unwritten one and starts the writer on
    /// `tasks` when none runs. `failed` wraps the last write error of a
    /// writer run.
    pub fn publish<M: Send + 'static>(
        &self,
        tasks: &Tasks<M>,
        snapshot: T,
        failed: impl FnOnce(String) -> M + Send + 'static,
    ) -> Result<(), SpawnError> {
        {
            let mut slot = lock(&self.slot);
            slot.latest = Some(snapshot);
            if slot.writing {
                return Ok(());
            }
            slot.writing = true;
        }
        let shared = Arc::clone(&self.slot);
        let write = Arc::clone(&self.write);
        let coalesce = self.coalesce;
        let started = tasks.start(self.site, None, move |token| {
            let _unwound = Unwound(Arc::clone(&shared));
            let mut error = None;
            loop {
                token.wait(coalesce);
                let next = {
                    let mut slot = lock(&shared);
                    match slot.latest.take() {
                        Some(next) => next,
                        None => {
                            // Cleared under the lock that publish reads, so a
                            // snapshot stored after this starts a new writer.
                            slot.writing = false;
                            return error.map(failed);
                        }
                    }
                };
                if let Err(e) = write(&next) {
                    error = Some(e);
                }
            }
        });
        if started.is_err() {
            lock(&self.slot).writing = false;
        }
        started
    }

    /// True while a writer runs or a snapshot waits.
    pub fn pending(&self) -> bool {
        let slot = lock(&self.slot);
        slot.writing || slot.latest.is_some()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;
    use std::time::Instant;

    use super::*;
    use crate::dispatch::{Dispatcher, ManualDispatcher};

    #[derive(Debug, PartialEq)]
    enum Msg {
        Busy,
        Failed(String),
    }

    fn tasks() -> (Arc<ManualDispatcher<Msg>>, Tasks<Msg>) {
        let d = Arc::new(ManualDispatcher::default());
        let post: Arc<dyn Dispatcher<Msg>> = d.clone();
        (d, Tasks::new(post, || Msg::Busy))
    }

    fn wait_idle<T: Send + 'static>(flush: &Flush<T>) {
        let start = Instant::now();
        while flush.pending() {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "writer still running"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_burst_writes_the_latest_snapshot_once() {
        let (d, tasks) = tasks();
        let written = Arc::new(Mutex::new(Vec::new()));
        let w = Arc::clone(&written);
        let flush = Flush::new(
            Site::SavePrefs,
            Arc::new(move |v: &u32| {
                w.lock().unwrap().push(*v);
                Ok(())
            }),
        );
        for v in 1..=20 {
            flush.publish(&tasks, v, Msg::Failed).unwrap();
        }
        wait_idle(&flush);
        assert_eq!(*written.lock().unwrap(), vec![20]);
        flush.publish(&tasks, 21, Msg::Failed).unwrap();
        wait_idle(&flush);
        assert_eq!(*written.lock().unwrap(), vec![20, 21]);
        tasks.close(Duration::from_secs(5)).unwrap();
        let mut seen = Vec::new();
        d.drain(|m| seen.push(m)).unwrap();
        assert!(seen.is_empty(), "an upkeep write posts nothing: {seen:?}");
    }

    #[test]
    fn a_failed_write_is_reported_and_a_panic_frees_the_writer() {
        let (d, tasks) = tasks();
        let calls = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&calls);
        let flush = Flush::new(
            Site::SaveProfiles,
            Arc::new(move |v: &u32| {
                c.fetch_add(1, Ordering::SeqCst);
                match v {
                    1 => Err("disk full".to_string()),
                    2 => panic!("test panic"),
                    _ => Ok(()),
                }
            }),
        );
        flush.publish(&tasks, 1, Msg::Failed).unwrap();
        wait_idle(&flush);
        flush.publish(&tasks, 2, Msg::Failed).unwrap();
        wait_idle(&flush);
        flush.publish(&tasks, 3, Msg::Failed).unwrap();
        wait_idle(&flush);
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        tasks.close(Duration::from_secs(5)).unwrap();
        assert_eq!(tasks.take_panicked(), vec!["save-profiles".to_string()]);
        let mut seen = Vec::new();
        d.drain(|m| seen.push(m)).unwrap();
        assert_eq!(seen, vec![Msg::Failed("disk full".into())]);
    }

    #[test]
    fn close_writes_the_waiting_snapshot_at_once() {
        let (_d, tasks) = tasks();
        let (tx, rx) = mpsc::channel();
        // A writer that waited out this coalesce would outlive the close bound.
        let flush = Flush::new(
            Site::SavePrefs,
            Arc::new(move |v: &u32| tx.send(*v).map_err(|e| e.to_string())),
        )
        .with_coalesce(Duration::from_secs(600));
        flush.publish(&tasks, 7, Msg::Failed).unwrap();
        tasks.close(Duration::from_secs(30)).unwrap();
        assert_eq!(rx.try_recv(), Ok(7));
    }

    #[test]
    fn a_write_stuck_past_the_bound_is_abandoned() {
        let (_d, tasks) = tasks();
        let (release, held) = mpsc::channel::<()>();
        let held = Mutex::new(held);
        let flush = Flush::new(
            Site::SavePrefs,
            Arc::new(move |_: &u32| {
                let _ = held.lock().unwrap().recv_timeout(Duration::from_secs(30));
                Ok(())
            }),
        );
        flush.publish(&tasks, 1, Msg::Failed).unwrap();
        let start = Instant::now();
        let left = tasks.close(Duration::from_millis(300)).unwrap_err();
        assert!(start.elapsed() < Duration::from_secs(5));
        assert_eq!(left.0, vec!["save-prefs".to_string()]);
        release.send(()).unwrap();
        wait_idle(&flush);
    }
}
