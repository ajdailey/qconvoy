//! `WinDispatcher`: worker messages queued for the UI thread, which a
//! posted window message wakes.
//!
//! `post` from any thread queues the message and, unless a wake is already
//! pending, posts [`Wake::Drain`] to the main window. The window drains the
//! queue on the UI thread for at most [`DRAIN_BUDGET`] per wake and posts
//! another wake for the rest, so a burst of landed files yields to input
//! and painting. After [`WinDispatcher::dispose`], or once the window is
//! gone, every post is dropped.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use qconvoy_app::dispatch::Dispatcher;

use crate::sys::Hwnd;

/// How long one wake applies messages before it yields the loop.
pub const DRAIN_BUDGET: Duration = Duration::from_millis(30);

/// The `WM_APP` codes the frontend posts to its main window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Wake {
    /// Worker messages are queued.
    Drain = 1,
    /// The watchdog's probe.
    Probe = 2,
    /// A log line arrived.
    Log = 3,
    /// UI work deferred from a controller call is queued.
    Deferred = 4,
    /// A worker rendered UI icons.
    Icons = 5,
}

impl Wake {
    /// The wake of `WM_APP + code`.
    pub fn of(code: u32) -> Option<Wake> {
        [
            Wake::Drain,
            Wake::Probe,
            Wake::Log,
            Wake::Deferred,
            Wake::Icons,
        ]
        .into_iter()
        .find(|w| *w as u32 == code)
    }

    /// Posts this wake to `hwnd`; false when the window is gone.
    pub fn post(self, hwnd: Hwnd) -> bool {
        hwnd.post_app(self as u32)
    }
}

/// The dispatcher of one main window.
pub struct WinDispatcher<M> {
    queue: Mutex<VecDeque<M>>,
    pending: AtomicBool,
    disposed: AtomicBool,
    window: Hwnd,
}

impl<M> WinDispatcher<M> {
    /// A dispatcher waking `window`.
    pub fn new(window: Hwnd) -> WinDispatcher<M> {
        WinDispatcher {
            queue: Mutex::new(VecDeque::new()),
            pending: AtomicBool::new(false),
            disposed: AtomicBool::new(false),
            window,
        }
    }

    fn lock(&self) -> MutexGuard<'_, VecDeque<M>> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Applies queued messages in order through `apply` until the queue is
    /// empty, `apply` returns false, or [`DRAIN_BUDGET`] passed; then posts
    /// another wake for what is left. Runs on the UI thread; the queue is
    /// not locked while `apply` runs.
    pub fn drain(&self, mut apply: impl FnMut(M) -> bool) {
        self.pending.store(false, Ordering::Release);
        let start = Instant::now();
        loop {
            let next = self.lock().pop_front();
            let Some(msg) = next else { return };
            if !apply(msg) || start.elapsed() >= DRAIN_BUDGET {
                break;
            }
        }
        if !self.lock().is_empty() && !self.pending.swap(true, Ordering::AcqRel) {
            Wake::Drain.post(self.window);
        }
    }

    /// Queued messages.
    pub fn queued(&self) -> usize {
        self.lock().len()
    }

    /// Drops every queued message and every later post.
    pub fn dispose(&self) {
        self.disposed.store(true, Ordering::Release);
        self.lock().clear();
    }
}

impl<M: Send> Dispatcher<M> for WinDispatcher<M> {
    fn post(&self, msg: M) {
        if self.disposed.load(Ordering::Acquire) {
            return;
        }
        self.lock().push_back(msg);
        if !self.pending.swap(true, Ordering::AcqRel) && !Wake::Drain.post(self.window) {
            // The window is gone: nothing drains again.
            self.dispose();
        }
    }
}
