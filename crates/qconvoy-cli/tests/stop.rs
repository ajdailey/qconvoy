//! Stop paths of the `qconvoy` process: each ends through the ordered
//! shutdown with the expected exit code and nothing left open. Unix sends
//! SIGINT, SIGTERM and SIGHUP; Windows sends CTRL_BREAK through
//! `GenerateConsoleCtrlEvent` where the runner has a console, and skips
//! otherwise. CTRL_C, CTRL_CLOSE, CTRL_LOGOFF and CTRL_SHUTDOWN cannot be
//! sent to one child process and are not tested.

mod common;

use std::time::Duration;

use common::*;
use qconvoy_sys::stop::{StopEvent, request_stop};

/// Waits for exit and checks the code and that the shutdown was not forced.
fn ended(mut child: Running, code: i32) {
    let status = child.wait_exit(Duration::from_secs(20));
    let stderr = child.stderr();
    assert_eq!(status.code(), Some(code), "{stderr}");
    assert!(!stderr.contains("still running"), "{stderr}");
}

#[cfg(unix)]
#[test]
fn a_receiver_stops_cleanly_on_sigint_sigterm_and_sighup() {
    let _watchdog = watchdog("a_receiver_stops_cleanly_on_sigint_sigterm_and_sighup");
    for event in [
        StopEvent::Interrupt,
        StopEvent::Terminate,
        StopEvent::Hangup,
    ] {
        let dir = TempDir::new("stop-rx");
        let (rx, _) = receiver(dir.path(), |_| {});
        request_stop(rx.child.id(), event).expect("signal");
        ended(rx, 0);
    }
}

#[cfg(unix)]
#[test]
fn a_sender_waiting_on_its_peer_stops_on_sigint_with_code_4() {
    let _watchdog = watchdog("a_sender_waiting_on_its_peer_stops_on_sigint_with_code_4");
    let dir = TempDir::new("stop-tx");
    // A peer that accepts and never answers holds the sender in its handshake.
    let peer = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = peer.local_addr().expect("addr").to_string();
    let file = dir.path().join("a.txt");
    std::fs::write(&file, b"alpha").expect("write");
    let mut cmd = qconvoy(dir.path());
    cmd.args(["send", "--peer", &addr, "--key-file"])
        .arg(key_file(dir.path()))
        .arg(&file);
    let tx = Running::spawn(cmd);
    let (held, _) = peer.accept().expect("accept");
    request_stop(tx.child.id(), StopEvent::Interrupt).expect("signal");
    ended(tx, 4);
    drop(held);
}

#[cfg(windows)]
#[test]
fn a_receiver_stops_cleanly_on_ctrl_break() {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    let _watchdog = watchdog("a_receiver_stops_cleanly_on_ctrl_break");
    let dir = TempDir::new("stop-rx");
    let (rx, _) = receiver(dir.path(), |c| {
        c.creation_flags(CREATE_NEW_PROCESS_GROUP);
    });
    if let Err(e) = request_stop(rx.child.id(), StopEvent::Break) {
        eprintln!("skipped: GenerateConsoleCtrlEvent failed ({e}); the runner has no console");
        return;
    }
    ended(rx, 0);
}
