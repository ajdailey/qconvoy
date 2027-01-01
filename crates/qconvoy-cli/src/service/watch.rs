//! The check after `service install --start`: the service runs one process
//! for the whole window, or the command fails with the service's state and
//! the line that explains it.

use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::time::{Duration, SystemTime};

use qconvoy_core::escape;
use qconvoy_core::logfile::utc;
use qconvoy_sys::file::open_no_follow;
use qconvoy_sys::service::Host;

/// Samples [`watch`] takes after a start, [`POLL`] apart: about 5 s.
pub const SAMPLES: u32 = 20;
/// The time between samples.
pub const POLL: Duration = Duration::from_millis(250);
/// The log file tail [`reason`] reads at most.
const LOG_TAIL: u64 = 64 * 1024;
/// The marker of an ERROR line in the receiver's log format.
const ERROR: &str = " ERROR [";

/// Samples the service's state `samples` times, `poll` apart. Fails with the
/// state text when a sample finds it not running or running a process other
/// than the first sample's. systemd and the service control manager restart
/// a failed service after 5 s, so a crash in the window shows in a sample.
pub fn watch(host: &dyn Host, samples: u32, poll: Duration) -> Result<(), String> {
    let mut first = None;
    for n in 0..samples {
        if n > 0 {
            std::thread::sleep(poll);
        }
        let state = host.state().map_err(|e| format!("service state: {e}"))?;
        if !state.running {
            return Err(state.text);
        }
        let first = *first.get_or_insert(state.pid);
        if first != state.pid {
            return Err(format!(
                "{}, restarted: process {first}, then {}",
                state.text, state.pid
            ));
        }
    }
    Ok(())
}

/// The line that explains a failed start: the last ERROR line the receiver
/// wrote to `log` since `since`, else the last ERROR line in `manager`, else
/// the first `manager` line naming a failure, else the last `manager` line.
/// Escaped: the service account can write the log.
pub fn reason(log: &Path, since: SystemTime, manager: &[String]) -> Option<String> {
    let since = utc(since);
    let logged = tail(log).ok().and_then(|text| {
        text.lines()
            .filter(|l| {
                l.get(..since.len())
                    .is_some_and(|t| is_time(t) && t >= since.as_str())
            })
            .rfind(|l| l.contains(ERROR))
            .map(str::to_string)
    });
    let line = logged
        .or_else(|| manager.iter().rfind(|l| l.contains(ERROR)).cloned())
        .or_else(|| manager.iter().find(|l| l.contains("Failed")).cloned())
        .or_else(|| manager.last().cloned())?;
    Some(escape::line(&line))
}

/// True for text in the form of [`utc`].
fn is_time(text: &str) -> bool {
    let form = utc(SystemTime::UNIX_EPOCH);
    text.len() == form.len()
        && text.bytes().zip(form.bytes()).all(|(t, f)| match f {
            b'0'..=b'9' => t.is_ascii_digit(),
            _ => t == f,
        })
}

/// The last [`LOG_TAIL`] bytes of `path` from the first whole line. The
/// service account can replace the log, so a link is not followed and only a
/// regular file is read.
fn tail(path: &Path) -> io::Result<String> {
    let mut f = open_no_follow(path)?;
    let meta = f.metadata()?;
    if !meta.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let len = meta.len();
    let start = len.saturating_sub(LOG_TAIL);
    f.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    f.take(LOG_TAIL).read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Ok(match (start, text.split_once('\n')) {
        (0, _) | (_, None) => text,
        (_, Some((_, rest))) => rest.to_string(),
    })
}
