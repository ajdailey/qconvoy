//! `StopListener` in this process: one per process, requests, wakes and
//! timeouts, and the refusals of `request_stop` and `ConsoleChild`.

#[cfg(not(windows))]
use std::io::ErrorKind;
#[cfg(unix)]
use std::time::Duration;

use qconvoy_sys::stop::StopEvent;
#[cfg(unix)]
use qconvoy_sys::stop::{StopListener, Wake, request_stop};

#[test]
fn stop_events_display_their_platform_names() {
    let interrupt = if cfg!(windows) { "CTRL_C" } else { "SIGINT" };
    let names = [
        (StopEvent::Interrupt, interrupt),
        (StopEvent::Terminate, "SIGTERM"),
        (StopEvent::Hangup, "SIGHUP"),
        (StopEvent::Break, "CTRL_BREAK"),
        (StopEvent::Close, "CTRL_CLOSE"),
        (StopEvent::Logoff, "CTRL_LOGOFF"),
        (StopEvent::Shutdown, "CTRL_SHUTDOWN"),
    ];
    for (event, name) in names {
        assert_eq!(event.to_string(), name);
    }
}

#[cfg(unix)]
#[test]
fn a_listener_returns_requests_then_wakes_then_timeouts() {
    let listener = StopListener::install().unwrap();
    let second = StopListener::install().err().map(|e| e.kind());
    assert_eq!(second, Some(ErrorKind::AlreadyExists));
    assert_eq!(
        listener.wait(Duration::from_millis(20)).unwrap(),
        Wake::Timeout
    );
    listener.waker().wake();
    assert_eq!(listener.wait(Duration::from_secs(5)).unwrap(), Wake::Woken);
    request_stop(std::process::id(), StopEvent::Terminate).unwrap();
    assert_eq!(
        listener.wait(Duration::from_secs(5)).unwrap(),
        Wake::Stop(StopEvent::Terminate)
    );
    listener.finished();
    drop(listener);
    let again = StopListener::install();
    assert!(again.is_ok(), "dropping the listener frees the slot");
}

#[cfg(unix)]
#[test]
fn request_stop_refuses_windows_events_and_bad_pids() {
    let me = std::process::id();
    for event in [
        StopEvent::Break,
        StopEvent::Close,
        StopEvent::Logoff,
        StopEvent::Shutdown,
    ] {
        let kind = request_stop(me, event).err().map(|e| e.kind());
        assert_eq!(kind, Some(ErrorKind::Unsupported), "{event}");
    }
    for pid in [0, u32::MAX] {
        let kind = request_stop(pid, StopEvent::Terminate)
            .err()
            .map(|e| e.kind());
        assert_eq!(kind, Some(ErrorKind::InvalidInput), "pid {pid}");
    }
}

#[cfg(not(windows))]
#[test]
fn a_console_child_is_unsupported_outside_windows() {
    let exe = std::env::current_exe().unwrap();
    let kind = qconvoy_sys::stop::ConsoleChild::spawn(&exe, &[])
        .err()
        .map(|e| e.kind());
    assert_eq!(kind, Some(ErrorKind::Unsupported));
}
