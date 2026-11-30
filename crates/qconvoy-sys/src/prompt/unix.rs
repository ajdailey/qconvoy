//! `/dev/tty` with `ECHO` cleared through termios, read without blocking in
//! 50 ms steps.
//!
//! The read is non-blocking, so `canceled` is checked every step even on a
//! terminal `poll` cannot wait on; there `poll` reports `POLLNVAL` and the
//! step is a sleep.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::time::Duration;

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
use rustix::termios::{LocalModes, OptionalActions, Termios, tcgetattr, tcsetattr};

use zeroize::Zeroizing;

use super::{CHUNK, MAX_LINE, finish, line_buffer, too_long};

const STEP: Duration = Duration::from_millis(50);

const STEP_TIMESPEC: Timespec = Timespec {
    tv_sec: 0,
    tv_nsec: 50_000_000,
};

/// Restores the saved terminal modes and file status flags when dropped.
struct EchoOff<'a> {
    tty: &'a File,
    saved: Termios,
    flags: OFlags,
}

impl Drop for EchoOff<'_> {
    fn drop(&mut self) {
        let _ = tcsetattr(self.tty, OptionalActions::Now, &self.saved);
        let _ = fcntl_setfl(self.tty, self.flags);
        let _ = (&*self.tty).write_all(b"\n");
    }
}

/// Waits up to [`STEP`] for `tty` to be readable. Where `poll` reports
/// `POLLNVAL` for the device it sleeps for the step instead.
fn wait(tty: &File) -> io::Result<()> {
    let mut fds = [PollFd::new(tty, PollFlags::IN)];
    match poll(&mut fds, Some(&STEP_TIMESPEC)) {
        Ok(_) if fds[0].revents().contains(PollFlags::NVAL) => {
            std::thread::sleep(STEP);
            Ok(())
        }
        Ok(_) | Err(rustix::io::Errno::INTR) => Ok(()),
        Err(e) => Err(e.into()),
    }
}

pub(super) fn read_hidden(
    prompt: &str,
    canceled: &mut dyn FnMut() -> bool,
) -> io::Result<Option<Zeroizing<String>>> {
    let Ok(tty) = OpenOptions::new().read(true).write(true).open("/dev/tty") else {
        return Ok(None);
    };
    let saved = tcgetattr(&tty)?;
    let mut quiet = saved.clone();
    quiet.local_modes.remove(LocalModes::ECHO);
    (&tty).write_all(prompt.as_bytes())?;
    let flags = fcntl_getfl(&tty)?;
    tcsetattr(&tty, OptionalActions::Now, &quiet)?;
    let _restore = EchoOff {
        tty: &tty,
        saved,
        flags,
    };
    fcntl_setfl(&tty, flags | OFlags::NONBLOCK)?;
    let mut line = line_buffer();
    let mut chunk = Zeroizing::new([0u8; CHUNK]);
    loop {
        if canceled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let n = match (&tty).read(&mut chunk[..]) {
            Ok(n) => n,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
            {
                wait(&tty)?;
                continue;
            }
            Err(e) => return Err(e),
        };
        line.extend_from_slice(chunk.get(..n).unwrap_or_default());
        if line.len() > MAX_LINE {
            return Err(too_long());
        }
        if n == 0 || line.contains(&b'\n') {
            break;
        }
    }
    let end = line
        .iter()
        .position(|&b| b == b'\n')
        .map_or(line.len(), |i| i.saturating_add(1));
    line.truncate(end);
    finish(line).map(Some)
}
