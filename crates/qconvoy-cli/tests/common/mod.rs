//! Shared helpers for the `qconvoy` process tests: temp directories, a hang
//! watchdog, and a child process whose stdout is read line by line.

// Test helpers outside #[test] functions, and test threads; a failure here
// fails the test.
#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::disallowed_methods
)]

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// Key text for tests; not a live key.
pub const KEY: &str =
    "qconvoy-key-v1:0101010101010101010101010101010101010101010101010101010101010101";

/// How long a test may run before [`Watchdog`] aborts the test process.
pub const HANG_LIMIT: Duration = Duration::from_secs(120);

/// Aborts the test process with the test's name after [`HANG_LIMIT`] unless
/// dropped first, so CI reports the hung test rather than a job timeout.
pub struct Watchdog(Option<mpsc::Sender<()>>);

pub fn watchdog(test: &'static str) -> Watchdog {
    let (tx, rx) = mpsc::channel::<()>();
    std::thread::spawn(move || {
        if let Err(RecvTimeoutError::Timeout) = rx.recv_timeout(HANG_LIMIT) {
            eprintln!("watchdog: {test} still running after {HANG_LIMIT:?}; aborting");
            std::process::abort();
        }
    });
    Watchdog(Some(tx))
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        if let Some(tx) = self.0.take() {
            let _ = tx.send(());
        }
    }
}

/// A fresh directory, removed by `Drop`. On Windows removal fails, and the
/// test with it, while a child still holds a file inside.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(tag: &str) -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir =
            std::env::temp_dir().join(format!("qconvoy-cli-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let removed = std::fs::remove_dir_all(&self.0);
        if !std::thread::panicking() {
            removed.expect("remove the test directory");
        }
    }
}

/// `qconvoy` with `--settings <dir>/settings`, so nothing is read or written
/// in the user's settings, and without `QCONVOY_KEY` from the environment.
pub fn qconvoy(dir: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_qconvoy"));
    c.env_remove("QCONVOY_KEY")
        .arg("--settings")
        .arg(dir.join("settings"))
        .stdin(Stdio::null());
    c
}

/// Writes [`KEY`] to `<dir>/k.key`, owner-only where the platform allows.
pub fn key_file(dir: &Path) -> PathBuf {
    let path = dir.join("k.key");
    std::fs::write(&path, KEY).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    path
}

/// A running child with its stdout lines on a channel. Dropping it kills a
/// child that is still running, so a failed test leaves no process behind.
pub struct Running {
    pub child: Child,
    lines: Receiver<String>,
    pub seen: Vec<String>,
}

impl Running {
    pub fn spawn(mut cmd: Command) -> Running {
        let mut child = cmd
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let (tx, lines) = mpsc::channel();
        let out = child.stdout.take().unwrap();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Running {
            child,
            lines,
            seen: Vec::new(),
        }
    }

    /// Waits up to `limit` for a stdout line starting with `prefix`, counting
    /// lines an earlier wait already read: sessions land in any order.
    pub fn wait_line(&mut self, prefix: &str, limit: Duration) -> String {
        if let Some(line) = self.seen.iter().find(|l| l.starts_with(prefix)) {
            return line.clone();
        }
        let end = Instant::now() + limit;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match self.lines.recv_timeout(left) {
                Ok(line) => {
                    self.seen.push(line.clone());
                    if line.starts_with(prefix) {
                        return line;
                    }
                }
                Err(_) => panic!("no line starting {prefix:?}; saw {:?}", self.seen),
            }
        }
    }

    /// Polls for exit every 20 ms for up to `limit`.
    pub fn wait_exit(&mut self, limit: Duration) -> ExitStatus {
        let end = Instant::now() + limit;
        while Instant::now() < end {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("still running after {limit:?}");
    }

    /// stderr, once the child has exited.
    pub fn stderr(&mut self) -> String {
        let mut text = String::new();
        if let Some(mut e) = self.child.stderr.take() {
            std::io::Read::read_to_string(&mut e, &mut text).unwrap();
        }
        text
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

/// Starts `qconvoy receive` on an ephemeral loopback port and returns it
/// with the bound address.
pub fn receiver(dir: &Path, extra: impl FnOnce(&mut Command)) -> (Running, String) {
    let mut cmd = qconvoy(dir);
    cmd.args(["receive", "--listen", "127.0.0.1:0", "--landing"])
        .arg(dir.join("in"))
        .arg("--key-file")
        .arg(key_file(dir));
    extra(&mut cmd);
    let mut rx = Running::spawn(cmd);
    let line = rx.wait_line("receiving on ", Duration::from_secs(20));
    let addr = line
        .trim_start_matches("receiving on ")
        .split(',')
        .next()
        .unwrap()
        .to_string();
    (rx, addr)
}
