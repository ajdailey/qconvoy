//! Stop requests: Unix SIGINT, SIGTERM and SIGHUP; Windows console CTRL_C,
//! CTRL_BREAK, CTRL_CLOSE, CTRL_LOGOFF and CTRL_SHUTDOWN.
//!
//! [`StopListener::install`] replaces the default action of each, which ends
//! the process without running destructors, with a request that
//! [`StopListener::wait`] returns. The Unix handler sets a flag and writes one
//! byte to a socket pair. The Windows handler queues the event; for
//! CTRL_CLOSE, CTRL_LOGOFF and CTRL_SHUTDOWN it then blocks until
//! [`StopListener::finished`] or [`HANDLER_WAIT`], because Windows ends the
//! process when the handler returns.

use std::fmt;
use std::io;
use std::time::Duration;

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix as imp;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as imp;

/// The longest a Windows CTRL_CLOSE, CTRL_LOGOFF or CTRL_SHUTDOWN handler
/// waits for [`StopListener::finished`]. Windows ends the process at its own
/// limit (5 s for CTRL_CLOSE) when that comes first.
pub const HANDLER_WAIT: Duration = Duration::from_secs(20);

/// One stop request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopEvent {
    /// SIGINT, or Windows CTRL_C.
    Interrupt,
    /// SIGTERM.
    Terminate,
    /// SIGHUP.
    Hangup,
    /// Windows CTRL_BREAK.
    Break,
    /// Windows CTRL_CLOSE: the console window is closing.
    Close,
    /// Windows CTRL_LOGOFF.
    Logoff,
    /// Windows CTRL_SHUTDOWN.
    Shutdown,
}

impl fmt::Display for StopEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            StopEvent::Interrupt if cfg!(windows) => "CTRL_C",
            StopEvent::Interrupt => "SIGINT",
            StopEvent::Terminate => "SIGTERM",
            StopEvent::Hangup => "SIGHUP",
            StopEvent::Break => "CTRL_BREAK",
            StopEvent::Close => "CTRL_CLOSE",
            StopEvent::Logoff => "CTRL_LOGOFF",
            StopEvent::Shutdown => "CTRL_SHUTDOWN",
        })
    }
}

/// What ended a [`StopListener::wait`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wake {
    /// A stop request.
    Stop(StopEvent),
    /// [`Waker::wake`] ran.
    Woken,
    /// The timeout passed.
    Timeout,
}

/// The installed handlers. One per process; dropping it removes them.
pub struct StopListener {
    imp: imp::Listener,
}

/// Wakes a [`StopListener::wait`] from another thread. Clones share the listener.
#[derive(Clone)]
pub struct Waker {
    imp: imp::Waker,
}

impl StopListener {
    /// Installs the handlers. A second listener in the process is `AlreadyExists`.
    pub fn install() -> io::Result<StopListener> {
        Ok(StopListener {
            imp: imp::Listener::install()?,
        })
    }

    /// A waker for this listener.
    pub fn waker(&self) -> Waker {
        Waker {
            imp: self.imp.waker(),
        }
    }

    /// Blocks until a stop request, a [`Waker::wake`] or `timeout`. Requests
    /// that arrived earlier are returned first, oldest first.
    pub fn wait(&self, timeout: Duration) -> io::Result<Wake> {
        self.imp.wait(timeout)
    }

    /// Releases a Windows handler blocked on CTRL_CLOSE, CTRL_LOGOFF or
    /// CTRL_SHUTDOWN once the ordered shutdown is done. Dropping the listener
    /// does the same.
    pub fn finished(&self) {
        self.imp.finished();
    }
}

impl Waker {
    /// Ends the current or next [`StopListener::wait`] with [`Wake::Woken`].
    pub fn wake(&self) {
        self.imp.wake();
    }
}

/// Delivers `event` to process `pid`, for tests of the stop paths: a signal
/// on Unix; on Windows only [`StopEvent::Break`], to a process started in a
/// new process group on this console. Other events are `Unsupported`.
pub fn request_stop(pid: u32, event: StopEvent) -> io::Result<()> {
    imp::request_stop(pid, event)
}
