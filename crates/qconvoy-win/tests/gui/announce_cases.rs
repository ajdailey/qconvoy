//! What a screen reader is given: the notification events a UI Automation
//! client in this process receives from both windows over a real send,
//! and the focus when the batch ends.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use qconvoy_app::send::{Add, SendMsg};
use qconvoy_win::announce::Kind;
use qconvoy_win::shell::Stop;
use qconvoy_win::sys::listener::{self, Heard};
use qconvoy_win::sys::{Hwnd, announcer, controls};

use super::harness::*;

pub const CASES: [(&str, fn()); 1] = [(
    "each_change_reaches_a_screen_reader_once",
    each_change_reaches_a_screen_reader_once,
)];

/// A UI Automation client on its own thread, listening to one window.
struct Listener {
    heard: Heard,
    done: Arc<AtomicBool>,
    stop: Sender<()>,
    thread: Option<JoinHandle<()>>,
}

impl Listener {
    /// Starts the client and handles messages until it has registered.
    fn start(window: Hwnd) -> Listener {
        let heard = Heard::default();
        let ready = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));
        let error = Arc::new(Mutex::new(None));
        let (stop, stopped) = mpsc::channel::<()>();
        let (h, r, d, e) = (heard.clone(), ready.clone(), done.clone(), error.clone());
        #[allow(clippy::disallowed_methods, reason = "the client's own thread")]
        let thread = std::thread::spawn(move || {
            let result = listener::listen(
                window,
                h,
                || r.store(true, Ordering::Release),
                || {
                    let _ = stopped.recv();
                },
            );
            if let Err(err) = result {
                eprintln!("listener: {err}");
                *e.lock().unwrap() = Some(err.to_string());
            }
            d.store(true, Ordering::Release);
        });
        let l = Listener {
            heard,
            done,
            stop,
            thread: Some(thread),
        };
        // Registration can wait for UI Automation's connection timeout once
        // for the window and once for the handler.
        let bound = Duration::from_millis(2 * u64::from(listener::CONNECTION_TIMEOUT_MS) + 5_000);
        assert!(
            pump_until(bound, || ready.load(Ordering::Acquire) || l.done()),
            "listener not registered"
        );
        assert!(
            ready.load(Ordering::Acquire),
            "listener ended before it registered: {:?}",
            error.lock().unwrap()
        );
        l
    }

    fn done(&self) -> bool {
        self.done.load(Ordering::Acquire)
    }

    fn heard(&self) -> Vec<String> {
        self.heard.lock().unwrap().clone()
    }

    /// Removes the client, handling messages until its thread ends.
    fn close(mut self) {
        let _ = self.stop.send(());
        assert!(pump_until(Duration::from_secs(10), || self.done()));
        if let Some(t) = self.thread.take() {
            t.join().unwrap();
        }
    }
}

/// The text of the announcement that ends the case's listening.
const MARKER: &str = "test-marker";

fn count(heard: &[String], text: &str) -> usize {
    heard.iter().filter(|h| *h == text).count()
}

/// Waits until `l` has heard `text`; fails naming everything heard.
fn hears(l: &Listener, text: &str) {
    assert!(
        pump_until(Duration::from_secs(30), || l
            .heard()
            .iter()
            .any(|h| h == text)),
        "{text:?} not heard; heard {:?}",
        l.heard()
    );
}

fn each_change_reaches_a_screen_reader_once() {
    let r = fixture("announce-receive");
    let s = send_fixture("announce-send");
    let heard_r = Listener::start(r.app.frame.window);
    let heard_s = Listener::start(s.app.frame.window);

    // The host provider of a plain static, for comparison.
    announcer::notify_host(r.app.frame.status, "host provider");

    let key = key_file(r.dir.path());
    let landing = r.dir.path().join("in");
    std::fs::create_dir_all(&landing).unwrap();
    let port = free_port();
    r.app.w.bind.set_text("127.0.0.1");
    r.app.w.port.set_text(&port.to_string());
    r.app.frame.shell.with("test-fields", |c| {
        c.set_landing(Some(landing.clone()));
        c.set_key_file(Some(key.clone()));
    });
    assert!(pump_until(Duration::from_secs(5), || r
        .app
        .w
        .receive
        .enabled()));
    controls::click(r.app.w.receive);
    hears(&heard_r, "Receiver: Listening");
    eprintln!(
        "host provider notification heard: {}",
        heard_r.heard().iter().any(|h| h == "host provider")
    );

    s.app.w.host.set_text("127.0.0.1");
    s.app.w.port.set_text(&port.to_string());
    s.app
        .frame
        .shell
        .with("test-key", |c| c.set_key_file(Some(key.clone())));
    s.app.frame.post(SendMsg::Added(Add {
        seq: None,
        at: None,
        rows: send_rows(s.dir.path(), &["one.txt", "two.txt"]),
        errors: Vec::new(),
        done: 0,
    }));
    assert!(pump_until(Duration::from_secs(5), || s
        .app
        .w
        .send
        .enabled()));
    s.app.w.send.focus();
    controls::click(s.app.w.send);
    let landed = pump_until(Duration::from_secs(30), || {
        s.app.cell(1, 2).is_some_and(|t| t.starts_with("Landed"))
            && s.app.cell(0, 2).is_some_and(|t| t.starts_with("Landed"))
    });
    assert!(
        landed,
        "rows {:?} {:?}, status {:?}, indicator {:?}",
        s.app.cell(0, 2),
        s.app.cell(1, 2),
        s.app.frame.status.text(),
        s.app.frame.indicator.state()
    );
    hears(&heard_s, "Connection: Not connected");
    assert!(pump_until(Duration::from_secs(10), || r
        .app
        .rows
        .borrow()
        .len()
        == 2));
    // A later announcement on each window: once it is heard, every one
    // raised before it has been.
    s.app.frame.announce(Kind::Connection, MARKER.into());
    r.app.frame.announce(Kind::Connection, MARKER.into());
    hears(&heard_s, MARKER);
    hears(&heard_r, MARKER);

    let (sent, got) = (heard_s.heard(), heard_r.heard());
    eprintln!("send heard {sent:?}");
    eprintln!("receive heard {got:?}");
    for text in ["Connection: Connected", "Connection: Not connected"] {
        assert_eq!(count(&sent, text), 1, "{text:?} in {sent:?}");
    }
    assert_eq!(count(&got, "Receiver: Listening"), 1, "{got:?}");
    assert!(count(&sent, "Connection: Connecting") <= 1, "{sent:?}");
    // Rows that land in one loop turn raise only the last row's message.
    for (heard, texts) in [
        (&sent, ["one.txt: Landed", "two.txt: Landed"]),
        (&got, ["Received one.txt", "Received two.txt"]),
    ] {
        let n: Vec<usize> = texts.iter().map(|t| count(heard, t)).collect();
        assert!(
            n.iter().all(|c| *c <= 1) && n.contains(&1),
            "{texts:?} in {heard:?}"
        );
    }

    // Send and Cancel are both off once every row landed: the focus moves
    // to Test Connection in the same button row.
    assert_eq!(
        Hwnd::focused(),
        s.app.w.test,
        "focus on {:?}",
        Hwnd::focused().text()
    );

    heard_s.close();
    heard_r.close();
    s.app.frame.window.close();
    r.app.frame.window.close();
    assert_eq!(s.app.frame.shell.stop(), Stop::Clean);
    assert_eq!(r.app.frame.shell.stop(), Stop::Clean);
}
