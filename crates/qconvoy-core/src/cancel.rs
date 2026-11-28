//! Cancel tokens shared between a [`crate::workers::Workers`] owner and its tasks.

use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// A cancel flag that a task polls and waits on. Clones share the flag.
#[derive(Debug, Clone, Default)]
pub struct CancelToken {
    inner: Arc<(Mutex<bool>, Condvar)>,
}

impl CancelToken {
    /// A token that is not canceled.
    pub fn new() -> CancelToken {
        CancelToken::default()
    }

    /// Cancels the token and wakes every [`Self::wait`].
    pub fn cancel(&self) {
        let (flag, cv) = &*self.inner;
        *flag.lock().unwrap_or_else(PoisonError::into_inner) = true;
        cv.notify_all();
    }

    /// True once [`Self::cancel`] has run.
    pub fn is_canceled(&self) -> bool {
        *self.inner.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Sleeps for `timeout` or until canceled; returns true when canceled.
    pub fn wait(&self, timeout: Duration) -> bool {
        let (flag, cv) = &*self.inner;
        let end = Instant::now() + timeout;
        let mut canceled = flag.lock().unwrap_or_else(PoisonError::into_inner);
        while !*canceled {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            canceled = cv
                .wait_timeout(canceled, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        *canceled
    }
}
