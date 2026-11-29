//! The path from a worker back to the UI thread.
//!
//! Each frontend implements [`Dispatcher`] over its event loop: `post` from
//! any thread queues a message, and the loop hands it to the controller on
//! the UI thread. [`ManualDispatcher`] is the implementation controller tests
//! drain by hand.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

/// Queues messages for the UI thread. `post` never blocks on the UI thread
/// and drops the message once the window is gone.
pub trait Dispatcher<M>: Send + Sync {
    /// Queues `msg` for the controller.
    fn post(&self, msg: M);
}

/// A drain from a thread other than the first one that drained.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OffThread {
    /// The thread that drained first.
    pub ui: ThreadId,
    /// The thread that drained now.
    pub now: ThreadId,
}

struct Queue<M> {
    items: VecDeque<M>,
    drainer: Option<ThreadId>,
}

/// A [`Dispatcher`] drained by hand. The first thread to drain is the UI
/// thread; a later drain from another thread fails with [`OffThread`].
/// After [`Self::dispose`] every post is dropped.
pub struct ManualDispatcher<M> {
    queue: Mutex<Queue<M>>,
    posted: Condvar,
    disposed: AtomicBool,
}

impl<M> Default for ManualDispatcher<M> {
    fn default() -> Self {
        ManualDispatcher {
            queue: Mutex::new(Queue {
                items: VecDeque::new(),
                drainer: None,
            }),
            posted: Condvar::new(),
            disposed: AtomicBool::new(false),
        }
    }
}

impl<M> ManualDispatcher<M> {
    fn lock(&self) -> MutexGuard<'_, Queue<M>> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `apply` on every queued message, in order, on this thread, and
    /// returns how many ran. Messages posted while `apply` runs wait for the
    /// next drain.
    pub fn drain(&self, mut apply: impl FnMut(M)) -> Result<usize, OffThread> {
        let items = {
            let mut q = self.lock();
            let now = std::thread::current().id();
            match q.drainer {
                Some(ui) if ui != now => return Err(OffThread { ui, now }),
                Some(_) => {}
                None => q.drainer = Some(now),
            }
            std::mem::take(&mut q.items)
        };
        let count = items.len();
        items.into_iter().for_each(&mut apply);
        Ok(count)
    }

    /// Waits up to `bound` for a message to be queued; true when one is.
    pub fn wait(&self, bound: Duration) -> bool {
        let start = Instant::now();
        let mut q = self.lock();
        while q.items.is_empty() {
            let left = bound.saturating_sub(start.elapsed());
            if left.is_zero() {
                return false;
            }
            q = self
                .posted
                .wait_timeout(q, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        true
    }

    /// The thread that drained first, if any.
    pub fn ui_thread(&self) -> Option<ThreadId> {
        self.lock().drainer
    }

    /// Drops every queued message and every later post.
    pub fn dispose(&self) {
        self.disposed.store(true, Ordering::SeqCst);
        self.lock().items.clear();
    }
}

impl<M: Send> Dispatcher<M> for ManualDispatcher<M> {
    fn post(&self, msg: M) {
        if self.disposed.load(Ordering::SeqCst) {
            return;
        }
        self.lock().items.push_back(msg);
        self.posted.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::disallowed_methods, reason = "a second thread to drain from")]
    fn a_drain_off_the_first_thread_fails() {
        let d = std::sync::Arc::new(ManualDispatcher::<u8>::default());
        d.post(1);
        assert_eq!(d.drain(|_| {}), Ok(1));
        let other = std::sync::Arc::clone(&d);
        let r = std::thread::spawn(move || other.drain(|_| {}))
            .join()
            .unwrap();
        assert!(r.is_err());
        d.dispose();
        d.post(2);
        assert_eq!(d.drain(|_| {}), Ok(0));
    }
}
