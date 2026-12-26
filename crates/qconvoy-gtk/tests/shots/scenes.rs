//! The scenes: QConvoy Receive listening on loopback, QConvoy Send part way
//! through a run to it, then the dialogs the user guide shows, in Light and
//! then Dark.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use gtk4::gio;
use gtk4::prelude::*;
use qconvoy_app::catalog;
use qconvoy_app::fields::{ReceiveFields, SendFields};
use qconvoy_app::keymap::Program;
use qconvoy_app::launch::{Mode, Settings};
use qconvoy_app::prefs::{Theme, WindowSize};
use qconvoy_app::profiles::ProfileId;
use qconvoy_gtk::{receive, send};
use qconvoy_proto::key::Psk;

use super::capture;
use super::engines::{FixedClock, FixedPeer, Offline, Scripted};
use super::harness::{
    WAIT, drain, find_search_entry, holds, list_rows, pump_until, settle, show, wait_for,
};

/// The mock key: a fixed public pattern, never a key in use.
const MOCK_KEY: [u8; 32] = [
    0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff,
    0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff,
];

/// First port tried for the receiver; the first free one from here is used,
/// so the port shown is the same on every run where it is free.
const FIRST_PORT: u16 = 49152;

/// The files in table order: name, size, and the bytes sent before a file
/// is held mid-transfer, a multiple of 1 MiB. Held files are sparse.
const FILES: [(&str, u64, Option<u64>); 7] = [
    ("survey-2026-11.csv", 48_213, None),
    ("site-photos.zip", 2_431_577, None),
    ("inspection-report.pdf", 861_204, None),
    ("sensor-archive-week48.tar", 20_447_232, Some(13 << 20)),
    ("firmware-image.bin", 9_437_184, Some(2 << 20)),
    ("calibration.log", 12_904, None),
    ("notes.txt", 2_048, None),
];

const LANDED: usize = 3;

const WINDOW: WindowSize = WindowSize {
    width: 860,
    height: 780,
};

fn settings(demo: &Path, name: &str) -> Settings {
    Settings {
        mode: Mode::Explicit,
        dir: demo.join(name),
        install_dir: demo.join("install"),
    }
}

fn application(id: &str) -> gtk4::Application {
    let app = gtk4::Application::builder()
        .application_id(id)
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.register(gio::Cancellable::NONE).unwrap();
    app
}

fn free_port() -> u16 {
    (FIRST_PORT..=u16::MAX)
        .find(|p| std::net::TcpListener::bind(("127.0.0.1", *p)).is_ok())
        .unwrap()
}

/// Writes the outgoing files; the paths in table order.
fn outgoing(demo: &Path) -> Vec<PathBuf> {
    let dir = demo.join("outgoing");
    std::fs::create_dir(&dir).unwrap();
    FILES
        .iter()
        .map(|(name, size, held)| {
            let path = dir.join(name);
            let file = std::fs::File::create(&path).unwrap();
            if held.is_some() {
                file.set_len(*size).unwrap();
            } else {
                let body: Vec<u8> = (0..*size).map(|i| (i * 31 % 251) as u8).collect();
                std::fs::write(&path, body).unwrap();
            }
            path
        })
        .collect()
}

fn action(window: &gtk4::ApplicationWindow, name: &str) {
    WidgetExt::activate_action(window, name, None).unwrap();
}

/// The shown window over `owner` whose title starts with `title`.
fn over(owner: &gtk4::ApplicationWindow, title: &str) -> Option<gtk4::Window> {
    let owner: &gtk4::Window = owner.upcast_ref();
    gtk4::Window::list_toplevels()
        .into_iter()
        .filter_map(|w| w.downcast::<gtk4::Window>().ok())
        .find(|w| {
            w.is_visible()
                && w.transient_for().as_ref() == Some(owner)
                && w.title().is_some_and(|t| t.starts_with(title))
        })
}

/// Closes `w` and waits until no window over `owner` has `title`.
fn close(owner: &gtk4::ApplicationWindow, w: &gtk4::Window, title: &str) {
    w.close();
    wait_for(|| {
        holds(
            over(owner, title).is_some(),
            false,
            &format!("{title} open"),
        )
    });
}

/// Opens the window `name` runs, waits for `title`, writes it and closes it.
fn dialog(owner: &gtk4::ApplicationWindow, name: &str, title: &str, path: &Path) {
    action(owner, name);
    assert!(
        pump_until(WAIT, || over(owner, title).is_some()),
        "{title} opens"
    );
    let w = over(owner, title).unwrap();
    settle(&w);
    capture::save(&w, path);
    close(owner, &w, title);
}

pub fn run(out: &Path, demo: &Path) {
    let guide = out.join("guide");
    std::fs::create_dir_all(&guide).unwrap();
    if let Err(e) = qconvoy_app::logs::install(Program::Send, &demo.join("logs")) {
        println!("shots: logger not installed: {e}");
    }
    let key = demo.join("demo.key");
    qconvoy_core::keyfile::write_key_file(&key, &Psk::from_bytes(MOCK_KEY)).unwrap();
    let landing = demo.join("landing");
    std::fs::create_dir(&landing).unwrap();
    let files = outgoing(demo);
    let port = free_port();

    // QConvoy Receive, listening.
    let mut rs = qconvoy_app::load::<ReceiveFields>(Program::Receive, settings(demo, "receive"));
    rs.prefs.theme = Theme::Light;
    rs.prefs.window = Some(WINDOW);
    let fields = ReceiveFields {
        bind: Some([127, 0, 0, 1].into()),
        port: Some(port),
        landing_dir: Some(landing),
        staging_dir: None,
        key_file: Some(key.clone()),
        allow: "127.0.0.0/8".into(),
    };
    let id = ProfileId::fresh().unwrap();
    rs.profiles.add(id.clone(), "Lab link", fields).unwrap();
    rs.profiles.select(&id).unwrap();
    let rx_app = application("io.github.ajdailey.qconvoy.ReceiveShots");
    let rx = receive::build_with(
        &rx_app,
        rs,
        Arc::new(FixedPeer),
        Arc::new(FixedClock::default()),
    );
    show(&rx.frame.window);
    action(&rx.frame.window, "win.receive");
    let receiving = || {
        let mut on = false;
        rx.frame.shell.with("shots", |c| on = c.receiving());
        on
    };
    assert!(pump_until(WAIT, receiving), "the receiver starts");

    // QConvoy Send, part way through the run.
    let mut ss = qconvoy_app::load::<SendFields>(Program::Send, settings(demo, "send"));
    ss.prefs.theme = Theme::Light;
    ss.prefs.window = Some(WINDOW);
    ss.fetch = Arc::new(Offline);
    ss.runtime = qconvoy_gtk::lifecycle::runtime();
    for (name, host) in [
        ("Archive server", "archive.example.net"),
        ("Field office", "receiver.example"),
    ] {
        let fields = SendFields {
            host: host.into(),
            ..SendFields::default()
        };
        ss.profiles
            .add(ProfileId::fresh().unwrap(), name, fields)
            .unwrap();
    }
    let fields = SendFields {
        host: "127.0.0.1".into(),
        port: Some(port),
        key_file: Some(key),
        ..SendFields::default()
    };
    let id = ProfileId::fresh().unwrap();
    ss.profiles.add(id.clone(), "Lab link", fields).unwrap();
    ss.profiles.select(&id).unwrap();
    let order = FILES.iter().map(|f| f.0.to_string()).collect();
    let stall: HashMap<String, u64> = FILES
        .iter()
        .filter_map(|(n, _, held)| held.map(|h| (n.to_string(), h)))
        .collect();
    let held = stall.len();
    let engine = Arc::new(Scripted::new(order, stall));
    let tx_app = application("io.github.ajdailey.qconvoy.SendShots");
    let tx = send::build_with(&tx_app, ss, engine.clone());
    show(&tx.frame.window);
    // One at a time: an added list is sorted by name.
    for (n, file) in files.into_iter().enumerate() {
        tx.frame
            .shell
            .with("shots", |c| c.add_paths(vec![file], None));
        let rows = u32::try_from(n + 1).unwrap();
        assert!(
            pump_until(WAIT, || tx.w.store().n_items() == rows),
            "row {rows} added"
        );
    }
    assert!(
        pump_until(WAIT, || tx.w.send.is_sensitive()),
        "Send is enabled"
    );
    // Before Send: Enter Key and Manage Profiles are off while sending.
    for (name, title, file) in [
        ("win.enter-key", catalog::ENTER_KEY_TITLE, "enter-key"),
        (
            "win.manage-profiles",
            catalog::MANAGE_TITLE,
            "manage-profiles",
        ),
        (
            "win.keyboard-shortcuts",
            catalog::SHORTCUTS_TITLE,
            "shortcuts",
        ),
        ("win.about", "QConvoy Send", "about"),
        (
            "win.check-for-updates",
            catalog::UPDATE_TITLE,
            "update-check",
        ),
    ] {
        dialog(
            &tx.frame.window,
            name,
            title,
            &guide.join(format!("{file}.png")),
        );
    }
    palette(&tx.frame.window, &guide.join("palette.png"));
    action(&tx.frame.window, "win.send");
    let landed = || {
        let mut n = 0;
        rx.frame.shell.with("shots", |c| n = c.log().rows().len());
        n == LANDED
            && engine.held.load(Ordering::SeqCst) == held
            && rx.frame.status.text() == catalog::receiving(&format!("127.0.0.1:{port}"), held)
    };
    if !pump_until(WAIT, landed) {
        let mut n = 0;
        rx.frame.shell.with("shots", |c| n = c.log().rows().len());
        panic!(
            "{n} landed, {} held; send: {}; receive: {}",
            engine.held.load(Ordering::SeqCst),
            tx.frame.status.text(),
            rx.frame.status.text()
        );
    }
    tx.w.selection.select_item(2, true);
    settle(&tx.frame.window);

    windows(&tx, &rx, out, &guide, "light");

    for w in [&tx.frame.window, &rx.frame.window] {
        WidgetExt::activate_action(w, "win.theme", Some(&"dark".to_variant())).unwrap();
    }
    settle(&tx.frame.window);
    settle(&rx.frame.window);
    windows(&tx, &rx, out, &guide, "dark");

    tx.quit();
    rx.quit();
    tx.frame.window.destroy();
    rx.frame.window.destroy();
    drain();
}

/// Opens and closes Show Log, which hides the New warning marker.
fn seen_log(owner: &gtk4::ApplicationWindow) {
    action(owner, "win.show-log");
    assert!(pump_until(WAIT, || over(owner, catalog::LOG_TITLE).is_some()));
    close(
        owner,
        &over(owner, catalog::LOG_TITLE).unwrap(),
        catalog::LOG_TITLE,
    );
}

/// Settles both windows until neither shows the New warning marker, opening
/// Show Log in each window that shows it. A theme switch in a debug build, or
/// host load, holds the UI loop past the watchdog's bound, and the late probe
/// logs a warning at any point before the capture.
fn no_marker(tx: &Rc<send::App>, rx: &Rc<receive::App>) {
    let shown = || {
        [
            (&tx.frame.window, tx.frame.warning.is_visible()),
            (&rx.frame.window, rx.frame.warning.is_visible()),
        ]
    };
    wait_for(|| {
        for (w, _) in shown().into_iter().filter(|s| s.1) {
            seen_log(w);
        }
        tx.w.table.grab_focus();
        settle(&tx.frame.window);
        settle(&rx.frame.window);
        let on = shown().iter().any(|s| s.1);
        holds(on, false, "a New warning marker after Show Log")
    });
}

/// The README pair and the guide's main windows in `theme`, captured with no
/// main-loop turn after [`no_marker`], so no marker appears in between.
fn windows(tx: &Rc<send::App>, rx: &Rc<receive::App>, out: &Path, guide: &Path, theme: &str) {
    no_marker(tx, rx);
    capture::pair(
        &tx.frame.window,
        &rx.frame.window,
        &out.join(format!("qconvoy-{theme}.png")),
    );
    if theme == "light" {
        capture::save(&tx.frame.window, &guide.join("send.png"));
        capture::save(&rx.frame.window, &guide.join("receive.png"));
    } else {
        capture::save(&tx.frame.window, &guide.join("send-dark.png"));
    }
}

/// The palette filtered to the profile entries.
fn palette(owner: &gtk4::ApplicationWindow, path: &Path) {
    let title = catalog::PALETTE_TITLE;
    action(owner, "win.command-palette");
    assert!(
        pump_until(WAIT, || over(owner, title).is_some()),
        "palette opens"
    );
    let w = over(owner, title).unwrap();
    let every = list_rows(w.upcast_ref());
    find_search_entry(w.upcast_ref()).unwrap().set_text("prof");
    wait_for(|| {
        holds(
            list_rows(w.upcast_ref()) < every,
            true,
            "the palette filtered",
        )
    });
    settle(&w);
    capture::save(&w, path);
    close(owner, &w, title);
}
