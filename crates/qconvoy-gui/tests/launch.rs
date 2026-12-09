//! Each AppKit program started as a child process, as a terminal starts
//! it: its window takes the focus. Runs on macOS only, in the logged-in
//! session of the macOS runners.

#![cfg(target_os = "macos")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

/// A temp directory removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> TempDir {
        let dir = std::env::temp_dir().join(format!("qconvoy-launch-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Stops the child with SIGTERM on drop, then kills it past 15 s.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = Command::new("kill")
            .args(["-TERM", &self.0.id().to_string()])
            .status();
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(15) {
            if let Ok(Some(_)) = self.0.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The process id of the frontmost application, through `lsappinfo`.
fn front_pid() -> Option<u32> {
    let out = Command::new("lsappinfo").arg("front").output().ok()?;
    let asn = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if asn.is_empty() {
        return None;
    }
    let out = Command::new("lsappinfo")
        .args(["info", "-only", "pid", &asn])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    text.rsplit('=').next()?.trim().parse().ok()
}

/// The command `ps` shows for `pid`, to name a frontmost application that
/// is not the one launched.
fn command_name(pid: u32) -> String {
    Command::new("ps")
        .args(["-o", "comm=", "-p", &pid.to_string()])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// How long a program has to become frontmost, startup included. On a fresh
/// macos-15-intel runner the first AppKit program took 0.9 to 5.3 s over 20
/// launches and more than 10 s twice in 4 earlier CI attempts, most of it
/// building its first window; the second took under 1 s.
const LAUNCH: Duration = Duration::from_secs(30);

fn takes_the_focus(exe: &str, tag: &str) -> Option<u32> {
    let dir = TempDir::new(tag);
    let child = Command::new(exe)
        .arg("--settings")
        .arg(dir.0.join("settings"))
        .spawn()
        .unwrap();
    let pid = child.id();
    let running = Running(child);
    let start = Instant::now();
    let mut front = None;
    while start.elapsed() < LAUNCH {
        front = front_pid();
        if front == Some(pid) {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let ms = start.elapsed().as_millis();
    drop(running);
    let name = front.map(command_name).unwrap_or_default();
    println!("launch: {tag} pid {pid} after {ms} ms, frontmost {front:?} {name}");
    front.filter(|f| *f == pid)
}

#[test]
fn each_program_takes_the_focus_at_launch() {
    let receive = takes_the_focus(env!("CARGO_BIN_EXE_qconvoy-receive"), "receive");
    let send = takes_the_focus(env!("CARGO_BIN_EXE_qconvoy-send"), "send");
    assert!(receive.is_some(), "qconvoy-receive is frontmost");
    assert!(send.is_some(), "qconvoy-send is frontmost");
}
