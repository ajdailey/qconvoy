//! `/dev/tty` with `ECHO` cleared through termios, polled in 50 ms steps.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::termios::{LocalModes, OptionalActions, Termios, tcgetattr, tcsetattr};

use zeroize::Zeroizing;

use super::{CHUNK, MAX_LINE, finish, line_buffer, too_long};

const STEP: Timespec = Timespec {
    tv_sec: 0,
    tv_nsec: 50_000_000,
};

/// Restores the saved terminal modes when dropped.
struct EchoOff<'a> {
    tty: &'a File,
    saved: Termios,
}

impl Drop for EchoOff<'_> {
    fn drop(&mut self) {
        let _ = tcsetattr(self.tty, OptionalActions::Now, &self.saved);
        let _ = (&*self.tty).write_all(b"\n");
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
    tcsetattr(&tty, OptionalActions::Now, &quiet)?;
    let _restore = EchoOff { tty: &tty, saved };
    let mut line = line_buffer();
    let mut chunk = Zeroizing::new([0u8; CHUNK]);
    loop {
        if canceled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let mut fds = [PollFd::new(&tty, PollFlags::IN)];
        match poll(&mut fds, Some(&STEP)) {
            Ok(0) => continue,
            Ok(_) => {}
            Err(rustix::io::Errno::INTR) => continue,
            Err(e) => return Err(e.into()),
        }
        let n = match (&tty).read(&mut chunk[..]) {
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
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
