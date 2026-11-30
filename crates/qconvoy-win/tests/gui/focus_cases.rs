//! The keyboard focus when a press disables the button holding it.

use std::time::Duration;

use qconvoy_app::send::{Add, SendMsg};
use qconvoy_win::shell::Stop;
use qconvoy_win::sys::{Hwnd, window};

use super::harness::*;

pub const CASES: [(&str, fn()); 2] = [
    (
        "receive_and_stop_hand_the_focus_to_each_other",
        receive_and_stop_hand_the_focus_to_each_other,
    ),
    (
        "send_and_cancel_hand_the_focus_to_each_other",
        send_and_cancel_hand_the_focus_to_each_other,
    ),
];

/// Focuses `button`, presses it with the space bar through the loop and
/// waits until the focus is on `then`.
fn press_and_expect(button: Hwnd, then: Hwnd, what: &str) {
    button.focus();
    assert_eq!(Hwnd::focused(), button, "{what}: the button takes no focus");
    window::post_space(button);
    assert!(
        pump_until(Duration::from_secs(10), || Hwnd::focused() == then),
        "{what}: focus on {:?} ({}), expected {:?} ({})",
        Hwnd::focused(),
        Hwnd::focused().text(),
        then,
        then.text()
    );
}

fn receive_and_stop_hand_the_focus_to_each_other() {
    let f = fixture("focus-receive");
    let w = &f.app.w;
    w.bind.set_text("127.0.0.1");
    w.port.set_text(&free_port().to_string());
    let landing = f.dir.path().join("in");
    std::fs::create_dir_all(&landing).unwrap();
    let key = key_file(f.dir.path());
    f.app.frame.shell.with("test-fields", |c| {
        c.set_landing(Some(landing.clone()));
        c.set_key_file(Some(key.clone()));
    });
    assert!(pump_until(Duration::from_secs(5), || w.receive.enabled()));
    press_and_expect(w.receive, w.stop, "Receive");
    assert!(pump_until(Duration::from_secs(5), || f
        .app
        .frame
        .status
        .text()
        .starts_with("Receiving on")));
    // Stop disables both buttons until the receiver ends; the focus waits
    // on a Tab stop, then moves to Receive.
    press_and_expect(w.stop, w.receive, "Stop");
    f.app.frame.window.close();
    assert_eq!(f.app.frame.shell.stop(), Stop::Clean);
}

fn send_and_cancel_hand_the_focus_to_each_other() {
    let f = send_fixture("focus-send");
    // A listener that never answers holds the send until Cancel.
    let silent = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let w = &f.app.w;
    w.host.set_text("127.0.0.1");
    w.port
        .set_text(&silent.local_addr().unwrap().port().to_string());
    let key = key_file(f.dir.path());
    f.app
        .frame
        .shell
        .with("test-key", |c| c.set_key_file(Some(key.clone())));
    let add = |names: &[&str]| {
        f.app.frame.post(SendMsg::Added(Add {
            seq: None,
            at: None,
            rows: send_rows(f.dir.path(), names),
            errors: Vec::new(),
            done: 0,
        }));
    };
    add(&["one.txt"]);
    assert!(pump_until(Duration::from_secs(5), || w.send.enabled()));
    press_and_expect(w.send, w.cancel, "Send");
    // The canceled row leaves nothing queued, so Send stays disabled and
    // the focus waits on a Tab stop until a new row enables it.
    window::post_space(w.cancel);
    assert!(
        pump_until(Duration::from_secs(10), || !w.cancel.enabled()
            && !Hwnd::focused().is_none()),
        "Cancel: the focus is on no control"
    );
    let waiting = Hwnd::focused();
    assert!(waiting.enabled() && waiting.root() == f.app.frame.window);
    add(&["two.txt"]);
    assert!(
        pump_until(Duration::from_secs(5), || Hwnd::focused() == w.send),
        "Cancel: focus on {} after Send was enabled",
        Hwnd::focused().text()
    );
    f.app.frame.window.close();
    assert_eq!(f.app.frame.shell.stop(), Stop::Clean);
    drop(silent);
}
