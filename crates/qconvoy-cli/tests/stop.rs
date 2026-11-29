//! Stop paths of the `qconvoy` process: each ends through the ordered
//! shutdown with the expected exit code and nothing left open. Unix sends
//! SIGINT, SIGTERM and SIGHUP; Windows sends CTRL_BREAK through
//! `GenerateConsoleCtrlEvent` where the runner has a console, and CTRL_CLOSE
//! by closing the receiver's pseudoconsole. CTRL_C cannot be sent to one
//! child process; CTRL_LOGOFF and CTRL_SHUTDOWN need a real session end.
//! None of these three is tested.

mod common;

use std::time::Duration;

use common::*;
use qconvoy_sys::stop::{StopEvent, request_stop};

/// The log at `path`, and its last line.
fn log_tail(path: &std::path::Path) -> (String, String) {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| format!("(no log: {e})"));
    let last = text.lines().last().unwrap_or_default().to_string();
    (text, last)
}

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
        let log = dir.path().join("q.log");
        let (rx, _) = receiver(dir.path(), |c| {
            c.arg("--log").arg(&log);
        });
        request_stop(rx.child.id(), event).expect("signal");
        ended(rx, 0);
        let (text, last) = log_tail(&log);
        assert!(last.ends_with("stopped, exit code 0"), "{event}: {text}");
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

/// Closing the receiver's pseudoconsole sends CTRL_CLOSE as the window's
/// close button does. Windows ends the process once the console handler
/// returns, so the last log line shows that the handler was held until the
/// shutdown, the final line and the flush were done.
#[cfg(windows)]
#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "a test thread drains the console"
)]
fn a_receiver_on_a_closed_console_logs_its_final_line() {
    use std::ffi::OsStr;
    use std::path::Path;
    use std::time::Instant;

    use qconvoy_sys::stop::ConsoleChild;

    /// Windows' exit status for a process ended by a console event.
    const STATUS_CONTROL_C_EXIT: u32 = 0xC000_013A;
    let _watchdog = watchdog("a_receiver_on_a_closed_console_logs_its_final_line");
    let dir = TempDir::new("stop-close");
    let (settings, landing, key) = (
        dir.path().join("settings"),
        dir.path().join("in"),
        key_file(dir.path()),
    );
    let log = dir.path().join("q.log");
    let args: Vec<&OsStr> = vec![
        "--settings".as_ref(),
        settings.as_os_str(),
        "receive".as_ref(),
        "--listen".as_ref(),
        "127.0.0.1:0".as_ref(),
        "--landing".as_ref(),
        landing.as_os_str(),
        "--key-file".as_ref(),
        key.as_os_str(),
        "--log".as_ref(),
        log.as_os_str(),
    ];
    let mut child = match ConsoleChild::spawn(Path::new(env!("CARGO_BIN_EXE_qconvoy")), &args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("skipped: no pseudoconsole ({e})");
            return;
        }
    };
    let mut output = child.output().expect("console output");
    let drain = std::thread::spawn(move || std::io::copy(&mut output, &mut std::io::sink()));
    let end = Instant::now() + Duration::from_secs(20);
    while !std::fs::read_to_string(&log).is_ok_and(|t| t.contains("receiving on ")) {
        assert!(Instant::now() < end, "the receiver did not start");
        std::thread::sleep(Duration::from_millis(50));
    }
    child.close_console();
    let code = child
        .wait(Duration::from_secs(20))
        .expect("wait")
        .expect("exited after CTRL_CLOSE");
    drop(child);
    let _ = drain.join();
    let (text, last) = log_tail(&log);
    assert!(text.contains("stop requested: CTRL_CLOSE"), "{text}");
    assert!(last.ends_with("stopped, exit code 0"), "{text}");
    assert!(
        code == 0 || code == STATUS_CONTROL_C_EXIT,
        "exit {code:#x}\n{text}"
    );
}
