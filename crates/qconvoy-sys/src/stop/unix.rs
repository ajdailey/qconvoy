//! SIGINT, SIGTERM and SIGHUP through `signal-hook`: each handler sets the
//! signal's flag and writes one byte to a socket pair the waiting thread reads.

use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use signal_hook::SigId;
use signal_hook::consts::signal::{SIGHUP, SIGINT, SIGTERM};

use super::{StopEvent, Wake};

static INSTALLED: AtomicBool = AtomicBool::new(false);

const SIGNALS: [(i32, StopEvent); 3] = [
    (SIGINT, StopEvent::Interrupt),
    (SIGTERM, StopEvent::Terminate),
    (SIGHUP, StopEvent::Hangup),
];

pub(super) struct Listener {
    flags: Vec<(Arc<AtomicBool>, StopEvent)>,
    ids: Vec<SigId>,
    reader: UnixStream,
    waker: Waker,
}

#[derive(Clone)]
pub(super) struct Waker {
    woken: Arc<AtomicBool>,
    writer: Arc<UnixStream>,
}

impl Listener {
    pub(super) fn install() -> io::Result<Listener> {
        if INSTALLED.swap(true, Ordering::SeqCst) {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let mut listener = match Listener::pipe() {
            Ok(l) => l,
            Err(e) => {
                INSTALLED.store(false, Ordering::SeqCst);
                return Err(e);
            }
        };
        for (signal, event) in SIGNALS {
            let flag = Arc::new(AtomicBool::new(false));
            // Actions run in registration order: the flag is set before the wake.
            listener
                .ids
                .push(signal_hook::flag::register(signal, Arc::clone(&flag))?);
            listener.ids.push(signal_hook::low_level::pipe::register(
                signal,
                listener.waker.writer.try_clone()?,
            )?);
            listener.flags.push((flag, event));
        }
        Ok(listener)
    }

    fn pipe() -> io::Result<Listener> {
        let (reader, writer) = UnixStream::pair()?;
        writer.set_nonblocking(true)?;
        Ok(Listener {
            flags: Vec::new(),
            ids: Vec::new(),
            reader,
            waker: Waker {
                woken: Arc::new(AtomicBool::new(false)),
                writer: Arc::new(writer),
            },
        })
    }

    pub(super) fn waker(&self) -> Waker {
        self.waker.clone()
    }

    pub(super) fn wait(&self, timeout: Duration) -> io::Result<Wake> {
        let start = Instant::now();
        let mut scratch = [0u8; 64];
        loop {
            if let Some((_, event)) = self
                .flags
                .iter()
                .find(|(f, _)| f.swap(false, Ordering::SeqCst))
            {
                return Ok(Wake::Stop(*event));
            }
            if self.waker.woken.swap(false, Ordering::SeqCst) {
                return Ok(Wake::Woken);
            }
            let left = timeout.saturating_sub(start.elapsed());
            if left.is_zero() {
                return Ok(Wake::Timeout);
            }
            self.reader
                .set_read_timeout(Some(left.max(Duration::from_millis(1))))?;
            match (&self.reader).read(&mut scratch) {
                Ok(0) => return Err(io::Error::other("stop pipe closed")),
                Ok(_) => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::Interrupted
                    ) => {}
                Err(e) => return Err(e),
            }
        }
    }

    // Unix handlers do not block; nothing waits for the shutdown.
    pub(super) fn finished(&self) {}
}

impl Drop for Listener {
    fn drop(&mut self) {
        for id in self.ids.drain(..) {
            signal_hook::low_level::unregister(id);
        }
        INSTALLED.store(false, Ordering::SeqCst);
    }
}

impl Waker {
    pub(super) fn wake(&self) {
        self.woken.store(true, Ordering::SeqCst);
        // A full socket buffer already holds a pending wake.
        let _ = (&*self.writer).write(&[1]);
    }
}

pub(super) fn request_stop(pid: u32, event: StopEvent) -> io::Result<()> {
    use rustix::process::{Pid, Signal, kill_process};
    let signal = match event {
        StopEvent::Interrupt => Signal::INT,
        StopEvent::Terminate => Signal::TERM,
        StopEvent::Hangup => Signal::HUP,
        _ => return Err(io::ErrorKind::Unsupported.into()),
    };
    let pid = i32::try_from(pid)
        .ok()
        .and_then(Pid::from_raw)
        .ok_or(io::ErrorKind::InvalidInput)?;
    Ok(kill_process(pid, signal)?)
}

/// No pseudoconsole outside Windows; the type has no values.
pub(super) enum ConsoleChild {}

impl ConsoleChild {
    pub(super) fn spawn(
        _program: &std::path::Path,
        _args: &[&std::ffi::OsStr],
    ) -> io::Result<ConsoleChild> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub(super) fn output(&mut self) -> Option<std::fs::File> {
        match *self {}
    }

    pub(super) fn close_console(&mut self) {
        match *self {}
    }

    pub(super) fn wait(&mut self, _limit: Duration) -> io::Result<Option<u32>> {
        match *self {}
    }
}
