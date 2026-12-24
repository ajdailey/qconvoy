//! [`Workers`]: the one owner of every thread a process starts.
//!
//! A task runs on its own named thread and receives the owner's
//! [`CancelToken`]. [`Workers::close`] cancels the token and waits for every
//! task inside one time bound, all tasks at once.
//!
//! Each new task's thread joins the threads that have finished before it
//! runs the task, so the handles held are bounded by the tasks running and
//! those ended since the last task's thread started, not by the tasks
//! started. [`Workers::spawn`] never waits for another thread to exit.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::cancel::CancelToken;

/// [`Workers::spawn`] after [`Workers::close`], or the OS refused a thread.
#[derive(Debug)]
pub enum SpawnError {
    /// The owner is closed.
    Closed,
    /// `std::thread::Builder::spawn` failed.
    Os(std::io::Error),
}

impl std::fmt::Display for SpawnError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SpawnError::Closed => f.write_str("workers closed"),
            SpawnError::Os(e) => write!(f, "cannot start a thread: {e}"),
        }
    }
}

impl std::error::Error for SpawnError {}

/// Tasks still running when the [`Workers::close`] bound expired, by thread name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StillRunning(pub Vec<String>);

#[derive(Default)]
struct Live {
    closed: bool,
    next: u64,
    names: BTreeMap<u64, String>,
    handles: Vec<JoinHandle<()>>,
    panicked: Vec<String>,
}

#[derive(Default)]
struct Inner {
    live: Mutex<Live>,
    changed: Condvar,
    busy: AtomicUsize,
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, Live> {
        self.live.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Joins the threads that have finished. A finished thread can still be
    /// exiting in the OS, and on a loaded Windows host that join measured
    /// 100 ms, so only a worker thread calls this.
    fn reap(&self) {
        let finished = {
            let mut live = self.lock();
            let (done, running) = std::mem::take(&mut live.handles)
                .into_iter()
                .partition::<Vec<_>, _>(JoinHandle::is_finished);
            live.handles = running;
            done
        };
        for done in finished {
            // A panic is already recorded by the task's exit guard.
            let _ = done.join();
        }
    }
}

/// The owner of every worker thread. Clones share the owner.
#[derive(Clone, Default)]
pub struct Workers {
    inner: Arc<Inner>,
    cancel: CancelToken,
}

/// Removes a task from the live set when its thread ends, panic included.
struct Exit {
    inner: Arc<Inner>,
    key: u64,
}

impl Drop for Exit {
    fn drop(&mut self) {
        let mut live = self.inner.lock();
        let name = live.names.remove(&self.key);
        if std::thread::panicking() {
            live.panicked.extend(name);
        }
        drop(live);
        self.inner.changed.notify_all();
    }
}

/// Holds one unit of the busy count; dropping it lowers the count on every
/// exit path, a panic included.
#[must_use]
pub struct BusyGuard {
    inner: Arc<Inner>,
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        self.inner.busy.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Workers {
    /// An open owner with a fresh cancel token.
    pub fn new() -> Workers {
        Workers::default()
    }

    /// The token every task receives.
    pub fn token(&self) -> &CancelToken {
        &self.cancel
    }

    /// Starts `task` on a thread named `name`.
    ///
    /// The task is in the live set before the closed flag is checked, so a
    /// task started while [`Self::close`] runs is either refused or waited on.
    pub fn spawn<F>(&self, name: &str, task: F) -> Result<(), SpawnError>
    where
        F: FnOnce(CancelToken) + Send + 'static,
    {
        let key = {
            let mut live = self.inner.lock();
            let key = live.next;
            live.next = live.next.wrapping_add(1);
            live.names.insert(key, name.to_string());
            if live.closed {
                live.names.remove(&key);
                return Err(SpawnError::Closed);
            }
            key
        };
        let exit = Exit {
            inner: Arc::clone(&self.inner),
            key,
        };
        let token = self.cancel.clone();
        #[allow(
            clippy::disallowed_methods,
            reason = "Workers is the one place threads start"
        )]
        let spawned = std::thread::Builder::new()
            .name(name.to_string())
            .spawn(move || {
                let exit = exit;
                exit.inner.reap();
                task(token);
            });
        match spawned {
            Ok(handle) => {
                self.inner.lock().handles.push(handle);
                Ok(())
            }
            Err(e) => Err(SpawnError::Os(e)),
        }
    }

    /// Raises the busy count until the guard drops.
    pub fn busy(&self) -> BusyGuard {
        self.inner.busy.fetch_add(1, Ordering::SeqCst);
        BusyGuard {
            inner: Arc::clone(&self.inner),
        }
    }

    /// The busy count.
    pub fn busy_count(&self) -> usize {
        self.inner.busy.load(Ordering::SeqCst)
    }

    /// Names of the tasks running now.
    pub fn running(&self) -> Vec<String> {
        self.inner.lock().names.values().cloned().collect()
    }

    /// Thread handles not yet joined.
    #[cfg(test)]
    fn unjoined(&self) -> usize {
        self.inner.lock().handles.len()
    }

    /// Names of tasks that ended in a panic, drained.
    pub fn take_panicked(&self) -> Vec<String> {
        std::mem::take(&mut self.inner.lock().panicked)
    }

    /// Waits up to `bound` for every task to end without canceling them.
    pub fn wait_idle(&self, bound: Duration) -> Result<(), StillRunning> {
        let start = Instant::now();
        let mut live = self.inner.lock();
        while !live.names.is_empty() {
            let left = bound.saturating_sub(start.elapsed());
            if left.is_zero() {
                return Err(StillRunning(live.names.values().cloned().collect()));
            }
            live = self
                .inner
                .changed
                .wait_timeout(live, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        let handles = std::mem::take(&mut live.handles);
        drop(live);
        for handle in handles {
            // A panic is already recorded by the task's exit guard.
            let _ = handle.join();
        }
        Ok(())
    }

    /// Refuses new tasks, cancels the token and waits up to `bound` for every
    /// task. Idempotent.
    pub fn close(&self, bound: Duration) -> Result<(), StillRunning> {
        self.inner.lock().closed = true;
        self.cancel.cancel();
        self.wait_idle(bound)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_cancels_and_joins_every_task() {
        let workers = Workers::new();
        for i in 0..4 {
            workers
                .spawn(&format!("t{i}"), |token| {
                    token.wait(Duration::from_secs(30));
                })
                .unwrap();
        }
        assert_eq!(workers.running().len(), 4);
        workers.close(Duration::from_secs(5)).unwrap();
        assert!(workers.running().is_empty());
        assert!(matches!(
            workers.spawn("late", |_| {}),
            Err(SpawnError::Closed)
        ));
    }

    #[test]
    fn spawn_joins_finished_threads() {
        let workers = Workers::new();
        for i in 0..1000 {
            workers.spawn(&format!("short-{i}"), |_| {}).unwrap();
        }
        // A thread counts as finished once its closure has returned, a little
        // after it leaves the live set.
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            workers.spawn("reap", |_| {}).unwrap();
            if workers.unjoined() <= 2 {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "{} handles held",
                workers.unjoined()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        workers.close(Duration::from_secs(5)).unwrap();
        assert_eq!(workers.unjoined(), 0);
    }

    /// Blocks its thread's exit, after the task returned, until released.
    struct HeldExit {
        release: std::sync::mpsc::Receiver<()>,
        done: Arc<std::sync::atomic::AtomicBool>,
    }

    impl Drop for HeldExit {
        fn drop(&mut self) {
            let _ = self.release.recv_timeout(Duration::from_secs(30));
            self.done.store(true, Ordering::SeqCst);
        }
    }

    thread_local! {
        static HELD: std::cell::RefCell<Option<HeldExit>> = const { std::cell::RefCell::new(None) };
    }

    #[test]
    fn spawn_does_not_wait_for_an_exiting_thread() {
        let workers = Workers::new();
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let d = Arc::clone(&done);
        workers
            .spawn("exiting", move |_| {
                HELD.with(|h| {
                    *h.borrow_mut() = Some(HeldExit {
                        release: rx,
                        done: d,
                    });
                });
            })
            .unwrap();
        // The thread counts as finished while its thread-local destructor,
        // which runs after the task, still waits for the release.
        let deadline = Instant::now() + Duration::from_secs(30);
        while !workers
            .inner
            .lock()
            .handles
            .iter()
            .all(JoinHandle::is_finished)
        {
            assert!(Instant::now() < deadline, "the task never returned");
            std::thread::yield_now();
        }
        workers.spawn("next", |_| {}).unwrap();
        assert!(
            !done.load(Ordering::SeqCst),
            "spawn joined a thread still exiting"
        );
        tx.send(()).unwrap();
        workers.close(Duration::from_secs(30)).unwrap();
        assert!(done.load(Ordering::SeqCst));
        assert_eq!(workers.unjoined(), 0);
    }

    #[test]
    fn a_task_past_the_bound_is_named() {
        let workers = Workers::new();
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        workers
            .spawn("stuck", move |_| {
                let _ = rx.recv_timeout(Duration::from_secs(30));
            })
            .unwrap();
        let err = workers.close(Duration::from_millis(50)).unwrap_err();
        assert_eq!(err, StillRunning(vec!["stuck".to_string()]));
        drop(tx);
        workers.wait_idle(Duration::from_secs(5)).unwrap();
    }

    #[test]
    fn a_panic_lowers_busy_and_is_reported() {
        let workers = Workers::new();
        let w = workers.clone();
        workers
            .spawn("boom", move |_| {
                let _busy = w.busy();
                panic!("test panic");
            })
            .unwrap();
        workers.close(Duration::from_secs(5)).unwrap();
        assert_eq!(workers.busy_count(), 0);
        assert_eq!(workers.take_panicked(), vec!["boom".to_string()]);
    }
}
