//! The keyboard focus when a press disables the button holding it.

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::time::Duration;

use gtk4::prelude::*;
use qconvoy_gtk::lifecycle::Stop;
use qconvoy_proto::key::Psk;

use super::harness::*;
use super::{receive_cases, send_cases};

fn focus(window: &impl IsA<gtk4::Window>) -> Option<gtk4::Widget> {
    gtk4::prelude::GtkWindowExt::focus(window)
}

fn key_file(dir: &std::path::Path) -> PathBuf {
    let path = dir.join("focus.key");
    qconvoy_core::keyfile::write_key_file(&path, &Psk::from_bytes([0x5a; 32])).unwrap();
    path
}

fn free_port() -> u16 {
    let l = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    l.local_addr().unwrap().port()
}

/// Focuses `button`, activates it as Space or Enter does and waits until
/// the focus is on `then`.
fn press_and_expect(
    window: &impl IsA<gtk4::Window>,
    button: &gtk4::Button,
    then: &gtk4::Button,
    what: &str,
) {
    assert!(button.grab_focus(), "{what}: the button takes no focus");
    button.activate();
    assert!(
        pump_until(Duration::from_secs(10), || focus(window).as_ref()
            == Some(then.upcast_ref())),
        "{what}: focus on {:?}",
        focus(window).map(|w| w.type_().name())
    );
}

/// Prints what GTK does with the focus of a widget made insensitive, with
/// no handoff: the reason for `qconvoy_gtk::focus`.
fn gtk_without_a_handoff() {
    let window = gtk4::Window::new();
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    let (a, b) = (gtk4::Button::with_label("a"), gtk4::Button::with_label("b"));
    row.append(&a);
    row.append(&b);
    window.set_child(Some(&row));
    window.present();
    pump(Duration::from_millis(50));
    a.grab_focus();
    a.set_sensitive(false);
    pump(Duration::from_millis(20));
    println!(
        "  GTK without a handoff: focus {:?}",
        focus(&window).map(|w| w.type_().name())
    );
    window.destroy();
}

pub fn receive_and_stop_hand_the_focus_to_each_other() {
    gtk_without_a_handoff();
    let f = receive_cases::fixture("focus-receive");
    let w = &f.app.w;
    w.bind.set_text("127.0.0.1");
    w.port.set_text(&free_port().to_string());
    let dir = TempDir::new("focus-receive-files");
    let landing = dir.path().join("in");
    std::fs::create_dir_all(&landing).unwrap();
    let key = key_file(dir.path());
    f.app.frame.shell.with("test-fields", |c| {
        c.set_landing(Some(landing.clone()));
        c.set_key_file(Some(key.clone()));
    });
    assert!(pump_until(Duration::from_secs(5), || w
        .receive
        .is_sensitive()));
    let window = &f.app.frame.window;
    press_and_expect(window, &w.receive, &w.stop, "Receive");
    assert!(pump_until(Duration::from_secs(5), || f
        .app
        .frame
        .status
        .text()
        .starts_with("Receiving on")));
    // Stop disables both buttons until the receiver ends; the focus waits
    // on a Tab stop, then moves to Receive.
    press_and_expect(window, &w.stop, &w.receive, "Stop");
    f.app.quit();
    assert_eq!(f.app.frame.shell.stop(), Stop::Clean);
}

pub fn send_and_cancel_hand_the_focus_to_each_other() {
    let f = send_cases::fixture("focus-send");
    // A listener that never answers holds the send until Cancel.
    let silent = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let w = &f.app.w;
    w.host.set_text("127.0.0.1");
    w.port
        .set_text(&silent.local_addr().unwrap().port().to_string());
    let dir = TempDir::new("focus-send-files");
    let key = key_file(dir.path());
    f.app
        .frame
        .shell
        .with("test-key", |c| c.set_key_file(Some(key.clone())));
    let add = |name: &str| {
        let p = dir.path().join(name);
        std::fs::write(&p, name.as_bytes()).unwrap();
        f.app
            .frame
            .shell
            .with("test-add", |c| c.add_paths(vec![p], None));
    };
    add("one.txt");
    assert!(pump_until(Duration::from_secs(5), || w.send.is_sensitive()));
    let window = &f.app.frame.window;
    press_and_expect(window, &w.send, &w.cancel, "Send");
    // The canceled row leaves nothing queued, so Send stays disabled and
    // the focus waits on a Tab stop until a new row enables it.
    w.cancel.activate();
    assert!(
        pump_until(Duration::from_secs(10), || !w.cancel.is_sensitive()
            && focus(window).is_some()),
        "Cancel: the focus is on no control"
    );
    let waiting = focus(window).unwrap();
    assert!(waiting.is_sensitive());
    add("two.txt");
    assert!(
        pump_until(Duration::from_secs(5), || focus(window).as_ref()
            == Some(w.send.upcast_ref())),
        "Cancel: focus on {:?} after Send was enabled",
        focus(window).map(|w| w.type_().name())
    );
    f.app.quit();
    assert_eq!(f.app.frame.shell.stop(), Stop::Clean);
    drop(silent);
}
