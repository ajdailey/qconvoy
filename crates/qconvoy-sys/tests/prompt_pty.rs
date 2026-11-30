//! `prompt::read_hidden` on a pseudo-terminal. Each case runs this test
//! binary again as a child in a new session whose controlling terminal is
//! the pty's slave side; the parent types on the master side and reads the
//! slave's terminal modes before, during and after the prompt.
//!
//! The child stays alive until the parent closes its stdin, so the slave
//! and its unread output outlive the prompt: on macOS the exit of a session
//! leader revokes its controlling terminal (assumed from the BSD `exit`
//! path, not measured).

#![cfg(any(target_os = "linux", target_os = "macos"))]
// Helper functions outside #[test] bodies and the watchdog threads; a
// failure there fails the test.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::disallowed_methods,
    clippy::print_stdout
)]

use std::env;
use std::fs::File;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use qconvoy_sys::prompt::{MAX_LINE, read_hidden};
use rustix::fs::{Mode, OFlags, fcntl_getfl, fcntl_setfl};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{LocalModes, tcgetattr};

const CASE: &str = "QCONVOY_PTY_CASE";
const SLAVE: &str = "QCONVOY_PTY_SLAVE";
const STOP: &str = "QCONVOY_PTY_STOP";
const MARK: &str = "pty-result: ";
const PROMPT: &str = "Key: ";
/// Bound of each wait in a case.
const LIMIT: Duration = Duration::from_secs(20);
/// Bound of a whole case; past it the process aborts naming the case.
const CASE_LIMIT: Duration = Duration::from_secs(60);
/// Silence on the master side that ends [`Pty::read_quiet`].
const QUIET: Duration = Duration::from_millis(200);

/// Aborts the process with the case's name after [`CASE_LIMIT`] unless
/// dropped first, so a hang in a blocking call fails fast and names the case.
struct Watchdog(Option<mpsc::Sender<()>>);

impl Watchdog {
    fn new(case: &'static str) -> Watchdog {
        let (tx, rx) = mpsc::channel::<()>();
        std::thread::spawn(move || {
            if let Err(RecvTimeoutError::Timeout) = rx.recv_timeout(CASE_LIMIT) {
                eprintln!("watchdog: {case} still running after {CASE_LIMIT:?}; aborting");
                std::process::abort();
            }
        });
        Watchdog(Some(tx))
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        if let Some(tx) = self.0.take() {
            let _ = tx.send(());
        }
    }
}

/// The child half of the tests below. Without `QCONVOY_PTY_CASE` it does
/// nothing. Otherwise it starts a session, takes the slave named in
/// `QCONVOY_PTY_SLAVE` as its terminal unless the case is `none`, runs the
/// prompt, cancels once the `QCONVOY_PTY_STOP` file exists, prints the
/// outcome after [`MARK`], and exits when its stdin closes or after
/// [`CASE_LIMIT`].
#[test]
fn pty_child() {
    let Ok(case) = env::var(CASE) else {
        return;
    };
    std::thread::spawn(|| {
        std::thread::sleep(CASE_LIMIT);
        std::process::exit(3);
    });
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
    let _ = std::io::stdin().read_to_end(&mut Vec::new());
}

/// The condition [`Pty::read_until`] waits for.
type Done<'a> = &'a dyn Fn(&[u8]) -> bool;

struct Pty {
    master: File,
    slave: File,
    name: String,
}

impl Pty {
    /// A new pty whose master side reads and writes without blocking.
    fn open() -> Pty {
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        grantpt(&master).unwrap();
        unlockpt(&master).unwrap();
        let name = ptsname(&master, Vec::new()).unwrap().into_string().unwrap();
        let slave = rustix::fs::open(&name, OFlags::RDWR | OFlags::NOCTTY, Mode::empty()).unwrap();
        let flags = fcntl_getfl(&master).unwrap();
        fcntl_setfl(&master, flags | OFlags::NONBLOCK).unwrap();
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

    /// Appends what the master side has to read now; false when nothing.
    fn read_now(&mut self, out: &mut Vec<u8>) -> bool {
        let mut buf = [0u8; 4096];
        match self.master.read(&mut buf) {
            Ok(n) => {
                out.extend_from_slice(&buf[..n]);
                n > 0
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => false,
            Err(e) => panic!("pty read: {e}; output {out:?}"),
        }
    }

    /// Reads the master side until `done` holds for everything read.
    fn read_until(&mut self, out: &mut Vec<u8>, done: Done<'_>) {
        let start = Instant::now();
        while !done(out) {
            assert!(start.elapsed() < LIMIT, "pty output: {out:?}");
            if !self.read_now(out) {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }

    /// Reads the master side until it has been silent for [`QUIET`].
    fn read_quiet(&mut self, out: &mut Vec<u8>) {
        let start = Instant::now();
        let mut last = Instant::now();
        while last.elapsed() < QUIET {
            assert!(start.elapsed() < LIMIT, "pty output: {out:?}");
            if self.read_now(out) {
                last = Instant::now();
            } else {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }

    /// Writes all of `bytes` to the master side.
    fn type_in(&mut self, mut bytes: &[u8]) {
        let start = Instant::now();
        while !bytes.is_empty() {
            assert!(start.elapsed() < LIMIT, "the pty input queue stays full");
            match self.master.write(bytes) {
                Ok(n) => bytes = &bytes[n..],
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(e) => panic!("pty write: {e}"),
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

/// The child process and the lines of its stdout; killed by `Drop` if it
/// is still running.
struct Prompt {
    child: Child,
    lines: Receiver<String>,
}

impl Prompt {
    fn spawn(case: &str, slave: Option<&str>, stop: &Path) -> Prompt {
        let mut cmd = Command::new(env::current_exe().unwrap());
        cmd.args(["pty_child", "--exact", "--nocapture", "--test-threads=1"])
            .env(CASE, case)
            .env(STOP, stop)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(name) = slave {
            cmd.env(SLAVE, name);
        }
        let mut child = cmd.spawn().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { return };
                if tx.send(line).is_err() {
                    return;
                }
            }
        });
        Prompt { child, lines }
    }

    /// Waits for the line the child prints after [`MARK`] and returns the
    /// rest of it. The child keeps running.
    fn outcome(&mut self) -> String {
        let end = Instant::now() + LIMIT;
        let mut seen = Vec::new();
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match self.lines.recv_timeout(left) {
                // libtest prints the test name on the same line.
                Ok(line) => match line.split_once(MARK) {
                    Some((_, rest)) => return rest.to_string(),
                    None => seen.push(line),
                },
                Err(e) => panic!("the prompt did not return ({e:?}); stdout {seen:?}"),
            }
        }
    }

    /// Closes the child's stdin and waits for it to exit successfully.
    fn finish(mut self) {
        drop(self.child.stdin.take());
        let start = Instant::now();
        let status = loop {
            if let Some(s) = self.child.try_wait().unwrap() {
                break s;
            }
            assert!(start.elapsed() < LIMIT, "the child did not exit");
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(status.success(), "child: {status}");
    }
}

impl Drop for Prompt {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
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
    pty.read_until(&mut shown, &prompted);
    let start = Instant::now();
    while pty.echo() {
        assert!(start.elapsed() < LIMIT, "echo stays on");
        std::thread::sleep(Duration::from_millis(10));
    }
    for (i, piece) in typed.iter().enumerate() {
        if i > 0 {
            pty.drained();
        }
        pty.type_in(piece);
    }
    if cancel {
        File::create(&stop.0).unwrap();
    }
    let outcome = child.outcome();
    assert!(pty.echo(), "echo is restored");
    let mut after = Vec::new();
    pty.read_quiet(&mut after);
    child.finish();
    (outcome, after)
}

#[test]
fn the_key_is_read_without_echo_and_echo_is_restored() {
    let _watchdog = Watchdog::new("the_key_is_read_without_echo_and_echo_is_restored");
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
    let _watchdog = Watchdog::new("end_of_file_returns_what_was_typed");
    // VEOF (Ctrl+D) ends a read without a newline.
    let (outcome, _) = run(&[b"ab\x04", b"\x04"], false);
    assert_eq!(outcome, "line [ab]");
}

#[test]
fn a_line_that_is_not_utf8_is_invalid_data() {
    let _watchdog = Watchdog::new("a_line_that_is_not_utf8_is_invalid_data");
    let (outcome, after) = run(&[b"\xff\xfe\n"], false);
    assert_eq!(outcome, "InvalidData: not UTF-8");
    assert!(!after.contains(&0xff));
}

#[test]
fn a_line_longer_than_the_limit_is_invalid_data() {
    let _watchdog = Watchdog::new("a_line_longer_than_the_limit_is_invalid_data");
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
    let _watchdog = Watchdog::new("a_cancel_interrupts_the_wait_and_restores_echo");
    let (outcome, _) = run(&[], true);
    assert!(outcome.starts_with("Interrupted"), "{outcome}");
}

#[test]
fn no_controlling_terminal_is_none() {
    let _watchdog = Watchdog::new("no_controlling_terminal_is_none");
    let stop = StopFile::new();
    let mut child = Prompt::spawn("none", None, &stop.0);
    assert_eq!(child.outcome(), "no terminal");
    child.finish();
}
