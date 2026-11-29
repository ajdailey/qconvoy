//! `prompt::read_hidden` on a pseudo-terminal. Each case runs this test
//! binary again as a child in a new session whose controlling terminal is
//! the pty's slave side; the parent types on the master side and reads the
//! slave's terminal modes before, during and after the prompt.

// Linux only: on macOS the cases hang (cause not measured).
#![cfg(target_os = "linux")]
// Helper functions outside #[test] bodies; a failure there fails the test.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::env;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use qconvoy_sys::prompt::{MAX_LINE, read_hidden};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{Mode, OFlags};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{LocalModes, tcgetattr};

const CASE: &str = "QCONVOY_PTY_CASE";
const SLAVE: &str = "QCONVOY_PTY_SLAVE";
const STOP: &str = "QCONVOY_PTY_STOP";
const MARK: &str = "pty-result: ";
const PROMPT: &str = "Key: ";
const LIMIT: Duration = Duration::from_secs(20);

/// The child half of the tests below. Without `QCONVOY_PTY_CASE` it does
/// nothing. Otherwise it starts a session, takes the slave named in
/// `QCONVOY_PTY_SLAVE` as its terminal unless the case is `none`, runs the
/// prompt, cancels once the `QCONVOY_PTY_STOP` file exists, and prints the
/// outcome after [`MARK`].
#[test]
fn pty_child() {
    let Ok(case) = env::var(CASE) else {
        return;
    };
    rustix::process::setsid().unwrap();
    let _tty = (case != "none").then(|| {
        let tty = File::options()
            .read(true)
            .write(true)
            .open(env::var(SLAVE).unwrap())
            .unwrap();
        rustix::process::ioctl_tiocsctty(&tty).unwrap();
        tty
    });
    let stop = env::var_os(STOP).map(PathBuf::from);
    let mut canceled = || stop.as_deref().is_some_and(Path::exists);
    let outcome = match read_hidden(PROMPT, &mut canceled) {
        Ok(None) => "no terminal".to_string(),
        Ok(Some(line)) => format!("line [{}]", line.as_str()),
        Err(e) => format!("{:?}: {e}", e.kind()),
    };
    println!("{MARK}{outcome}");
}

/// The condition [`Pty::read_until`] waits for.
type Done<'a> = &'a dyn Fn(&[u8]) -> bool;

struct Pty {
    master: File,
    slave: File,
    name: String,
}

impl Pty {
    fn open() -> Pty {
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        grantpt(&master).unwrap();
        unlockpt(&master).unwrap();
        let name = ptsname(&master, Vec::new()).unwrap().into_string().unwrap();
        let slave = rustix::fs::open(&name, OFlags::RDWR | OFlags::NOCTTY, Mode::empty()).unwrap();
        Pty {
            master: File::from(master),
            slave: File::from(slave),
            name,
        }
    }

    fn echo(&self) -> bool {
        tcgetattr(&self.slave)
            .unwrap()
            .local_modes
            .contains(LocalModes::ECHO)
    }

    /// Reads the master side until `done` holds for everything read, or
    /// until `quiet` passes with nothing to read when `done` is `None`.
    fn read_until(&mut self, out: &mut Vec<u8>, done: Option<Done<'_>>) {
        let start = Instant::now();
        let step = Timespec {
            tv_sec: 0,
            tv_nsec: 50_000_000,
        };
        loop {
            if done.is_some_and(|d| d(out)) {
                return;
            }
            assert!(start.elapsed() < LIMIT, "pty output: {out:?}");
            let mut fds = [PollFd::new(&self.master, PollFlags::IN)];
            if poll(&mut fds, Some(&step)).unwrap() == 0 {
                if done.is_none() {
                    return;
                }
                continue;
            }
            let mut buf = [0u8; 4096];
            match self.master.read(&mut buf) {
                Ok(n) => out.extend_from_slice(&buf[..n]),
                // Linux reports EIO once no process holds the slave side.
                Err(_) => return,
            }
        }
    }

    /// Waits until the child has read everything typed so far.
    fn drained(&self) {
        let start = Instant::now();
        while rustix::io::ioctl_fionread(&self.slave).unwrap() > 0 {
            assert!(start.elapsed() < LIMIT, "the prompt stopped reading");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// A path for the cancel file, removed by `Drop`.
struct StopFile(PathBuf);

impl StopFile {
    fn new() -> StopFile {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        StopFile(env::temp_dir().join(format!("qconvoy-pty-stop-{}-{n}", std::process::id())))
    }
}

impl Drop for StopFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The child process, killed by `Drop` if it is still running.
struct Prompt(Child);

impl Prompt {
    fn spawn(case: &str, slave: Option<&str>, stop: &Path) -> Prompt {
        let mut cmd = Command::new(env::current_exe().unwrap());
        cmd.args(["pty_child", "--exact", "--nocapture", "--test-threads=1"])
            .env(CASE, case)
            .env(STOP, stop)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(name) = slave {
            cmd.env(SLAVE, name);
        }
        Prompt(cmd.spawn().unwrap())
    }

    /// Waits for the child to exit and returns what it printed after
    /// [`MARK`].
    fn outcome(&mut self) -> String {
        let start = Instant::now();
        let status = loop {
            if let Some(s) = self.0.try_wait().unwrap() {
                break s;
            }
            assert!(start.elapsed() < LIMIT, "the prompt did not return");
            std::thread::sleep(Duration::from_millis(10));
        };
        let mut out = String::new();
        let mut err = String::new();
        self.0
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut out)
            .unwrap();
        self.0
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut err)
            .unwrap();
        assert!(status.success(), "{status}: {out}{err}");
        // libtest prints the test name on the same line.
        out.split_once(MARK)
            .and_then(|(_, rest)| rest.lines().next())
            .unwrap_or_else(|| panic!("no outcome: {out}{err}"))
            .to_string()
    }
}

impl Drop for Prompt {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

/// Runs the prompt, types each piece of `typed` once the child has read
/// the one before, and returns the outcome and what the terminal showed after the
/// prompt. Checks that echo is on before, off while the prompt waits, and
/// on again after it returns.
fn run(typed: &[&[u8]], cancel: bool) -> (String, Vec<u8>) {
    let mut pty = Pty::open();
    assert!(pty.echo(), "a new pty echoes");
    let stop = StopFile::new();
    let mut child = Prompt::spawn("tty", Some(&pty.name), &stop.0);
    let mut shown = Vec::new();
    let prompted = |out: &[u8]| out.ends_with(PROMPT.as_bytes());
    pty.read_until(&mut shown, Some(&prompted));
    let start = Instant::now();
    while pty.echo() {
        assert!(start.elapsed() < LIMIT, "echo stays on");
        std::thread::sleep(Duration::from_millis(10));
    }
    for (i, piece) in typed.iter().enumerate() {
        if i > 0 {
            pty.drained();
        }
        pty.master.write_all(piece).unwrap();
    }
    if cancel {
        File::create(&stop.0).unwrap();
    }
    let outcome = child.outcome();
    assert!(pty.echo(), "echo is restored");
    let mut after = Vec::new();
    pty.read_until(&mut after, None);
    (outcome, after)
}

#[test]
fn the_key_is_read_without_echo_and_echo_is_restored() {
    let (outcome, after) = run(&[b"s3cret-key\n"], false);
    assert_eq!(outcome, "line [s3cret-key]");
    let shown = String::from_utf8_lossy(&after);
    assert!(
        !shown.contains("s3cret"),
        "typed text was echoed: {shown:?}"
    );
    assert!(shown.contains('\n'), "the prompt ends its line: {shown:?}");
}

#[test]
fn end_of_file_returns_what_was_typed() {
    // VEOF (Ctrl+D) ends a read without a newline.
    let (outcome, _) = run(&[b"ab\x04", b"\x04"], false);
    assert_eq!(outcome, "line [ab]");
}

#[test]
fn a_line_that_is_not_utf8_is_invalid_data() {
    let (outcome, after) = run(&[b"\xff\xfe\n"], false);
    assert_eq!(outcome, "InvalidData: not UTF-8");
    assert!(!after.contains(&0xff));
}

#[test]
fn a_line_longer_than_the_limit_is_invalid_data() {
    // Each piece ends with VEOF and fits the smallest terminal line buffer
    // (1024 bytes on macOS); together they pass MAX_LINE.
    let piece: Vec<u8> = [b'a'; 1000].iter().chain(b"\x04").copied().collect();
    let pieces = vec![piece.as_slice(); MAX_LINE / 1000 + 1];
    let (outcome, _) = run(&pieces, false);
    assert_eq!(
        outcome,
        format!("InvalidData: line longer than {MAX_LINE} bytes")
    );
}

#[test]
fn a_cancel_interrupts_the_wait_and_restores_echo() {
    let (outcome, _) = run(&[], true);
    assert!(outcome.starts_with("Interrupted"), "{outcome}");
}

#[test]
fn no_controlling_terminal_is_none() {
    let stop = StopFile::new();
    let mut child = Prompt::spawn("none", None, &stop.0);
    assert_eq!(child.outcome(), "no terminal");
}
