//! Stop requests: Unix SIGINT, SIGTERM and SIGHUP; Windows console CTRL_C,
//! CTRL_BREAK, CTRL_CLOSE, CTRL_LOGOFF and CTRL_SHUTDOWN; the Windows service
//! Stop and Preshutdown controls.
//!
//! [`StopListener::install`] replaces the default action of each, which ends
//! the process without running destructors, with a request that
//! [`StopListener::wait`] returns. The Unix handler sets a flag and writes one
//! byte to a socket pair. The Windows handler queues the event; for
//! CTRL_CLOSE, CTRL_LOGOFF and CTRL_SHUTDOWN it then blocks until
//! [`StopListener::finished`] or [`HANDLER_WAIT`], because Windows ends the
//! process when the handler returns.

use std::ffi::OsStr;
use std::fmt;
use std::io;
use std::path::Path;
use std::time::Duration;

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix as imp;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as imp;
#[cfg(windows)]
mod windows_console;
#[cfg(unix)]
use unix::ConsoleChild as ConsoleImp;
#[cfg(windows)]
use windows_console::ConsoleChild as ConsoleImp;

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
    /// The Windows service Stop control.
    ServiceStop,
    /// The Windows service Preshutdown control.
    ServiceShutdown,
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
            StopEvent::ServiceStop => "SERVICE_CONTROL_STOP",
            StopEvent::ServiceShutdown => "SERVICE_CONTROL_PRESHUTDOWN",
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

/// Queues `event` for the installed listener, as a console event is: the
/// Windows service control handler's path into the ordered shutdown.
#[cfg(windows)]
pub(crate) fn deliver(event: StopEvent) {
    imp::deliver(event);
}

/// Ignores console close, logoff and shutdown events from now on: Windows
/// sends a service CTRL_LOGOFF whenever a user signs out.
#[cfg(windows)]
pub(crate) fn service_mode() {
    imp::service_mode();
}

/// A child process on a console of its own, for tests of the Windows
/// CTRL_CLOSE path. Dropping it ends the child if it is still running.
pub struct ConsoleChild {
    imp: ConsoleImp,
}

impl ConsoleChild {
    /// Starts `program` with `args` on a new pseudoconsole. `Unsupported`
    /// outside Windows.
    pub fn spawn(program: &Path, args: &[&OsStr]) -> io::Result<ConsoleChild> {
        Ok(ConsoleChild {
            imp: ConsoleImp::spawn(program, args)?,
        })
    }

    /// The console's output, once. The caller must read it to the end on a
    /// thread of its own: the console host blocks when the pipe is full.
    pub fn output(&mut self) -> Option<std::fs::File> {
        self.imp.output()
    }

    /// Closes the console, which sends the child CTRL_CLOSE.
    pub fn close_console(&mut self) {
        self.imp.close_console();
    }

    /// Waits up to `limit` for the child to exit; its exit code once it has.
    pub fn wait(&mut self, limit: Duration) -> io::Result<Option<u32>> {
        self.imp.wait(limit)
    }
}
