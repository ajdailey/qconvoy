//! The ordered shutdown. Every stop path enters [`Run::shutdown`]: a stop
//! request (SIGINT, SIGTERM, SIGHUP, a Windows console event) and the end of
//! the command alike. `main` then logs its last line, flushes the log, calls
//! [`Run::release`] and returns; nothing calls `std::process::exit`.

use std::io;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use log::{error, info};
use qconvoy_core::cancel::CancelToken;
use qconvoy_core::wire::TICK;
use qconvoy_core::workers::{StillRunning, Workers};
use qconvoy_sys::stop::{StopEvent, StopListener, Wake, Waker};

/// How long [`Run::shutdown`] waits for every worker thread to end.
pub const SHUTDOWN_BOUND: Duration = Duration::from_secs(10);

/// How [`Run::shutdown`] ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shutdown {
    /// Every worker ended inside the bound and none panicked.
    Clean,
    /// Every worker ended; at least one panicked.
    Panicked,
    /// The bound expired or a second stop request arrived; threads remain.
    Forced,
}

/// The stop listener and the owner of every worker thread.
pub struct Run {
    listener: StopListener,
    workers: Workers,
    stopped: Option<StopEvent>,
}

struct WakeOnDrop(Waker);

impl Drop for WakeOnDrop {
    fn drop(&mut self) {
        self.0.wake();
    }
}

/// The result of a job started by [`Run::start`], present once it returned.
pub struct Slot<T>(Arc<Mutex<Option<T>>>);

impl<T> Slot<T> {
    /// The job's result; `None` when it had not returned.
    pub fn take(&self) -> Option<T> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}

impl Run {
    /// Installs the stop handlers.
    pub fn new() -> io::Result<Run> {
        Ok(Run {
            listener: StopListener::install()?,
            workers: Workers::new(),
            stopped: None,
        })
    }

    /// The stop request that ended the wait, if one did.
    pub fn stopped(&self) -> Option<StopEvent> {
        self.stopped
    }

    /// The worker owner.
    pub fn workers(&self) -> &Workers {
        &self.workers
    }

    /// Records a pending stop request without blocking; true once one arrived.
    pub fn poll_stop(&mut self) -> bool {
        if self.stopped.is_none()
            && let Ok(Wake::Stop(event)) = self.listener.wait(Duration::ZERO)
        {
            info!("stop requested: {event}");
            self.stopped = Some(event);
        }
        self.stopped.is_some()
    }

    /// Starts `job` on a worker named `name`. Its return ends [`Self::wait`].
    pub fn start<T, F>(&self, name: &str, job: F) -> io::Result<Slot<T>>
    where
        T: Send + 'static,
        F: FnOnce(&Workers, &CancelToken) -> T + Send + 'static,
    {
        let slot = Arc::new(Mutex::new(None));
        let out = Arc::clone(&slot);
        let waker = self.listener.waker();
        let workers = self.workers.clone();
        self.workers
            .spawn(name, move |token| {
                // Wakes the waiting thread on every exit, a panic included.
                let _wake = WakeOnDrop(waker);
                let result = job(&workers, &token);
                *out.lock().unwrap_or_else(PoisonError::into_inner) = Some(result);
            })
            .map_err(io::Error::other)?;
        Ok(Slot(slot))
    }

    /// Blocks until a started job returns or a stop request arrives.
    pub fn wait(&mut self) {
        if self.stopped.is_some() {
            return;
        }
        loop {
            match self.listener.wait(Duration::from_secs(3600)) {
                Ok(Wake::Stop(event)) => {
                    info!("stop requested: {event}");
                    self.stopped = Some(event);
                    return;
                }
                Ok(Wake::Woken) => return,
                Ok(Wake::Timeout) => {}
                Err(e) => {
                    error!("stop listener failed: {e}");
                    return;
                }
            }
        }
    }

    /// Releases a Windows console handler held on CTRL_CLOSE, CTRL_LOGOFF or
    /// CTRL_SHUTDOWN, then removes the handlers. Windows ends the process as
    /// soon as that handler returns, so the caller writes its last log line
    /// and flushes the log first.
    pub fn release(self) {
        self.listener.finished();
    }

    /// Refuses new work, cancels every worker and waits up to
    /// [`SHUTDOWN_BOUND`] for all of them at once. A second stop request
    /// ends the wait early. Idempotent.
    pub fn shutdown(&mut self) -> Shutdown {
        self.poll_stop();
        let first = self.stopped;
        let _ = self.workers.close(Duration::ZERO);
        let start = Instant::now();
        let outcome = loop {
            let StillRunning(names) = match self.workers.wait_idle(TICK) {
                Ok(()) => break Shutdown::Clean,
                Err(still) => still,
            };
            if start.elapsed() >= SHUTDOWN_BOUND {
                error!(
                    "shutdown did not finish within {SHUTDOWN_BOUND:?}; still running: {}",
                    names.join(", ")
                );
                break Shutdown::Forced;
            }
            if let Ok(Wake::Stop(event)) = self.listener.wait(Duration::ZERO) {
                error!(
                    "second stop request ({event}{}); still running: {}",
                    first.map(|f| format!(" after {f}")).unwrap_or_default(),
                    names.join(", ")
                );
                break Shutdown::Forced;
            }
        };
        let panicked = self.workers.take_panicked();
        for name in &panicked {
            error!("thread {name} panicked");
        }
        match outcome {
            Shutdown::Clean if !panicked.is_empty() => Shutdown::Panicked,
            other => other,
        }
    }
}
