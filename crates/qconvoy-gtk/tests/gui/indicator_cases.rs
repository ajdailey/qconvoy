//! The GTK connection indicator: the word, its accessible name and the
//! dot's color follow the controller, in Light and Dark.

use std::time::Duration;

use gtk4::gdk;
use gtk4::prelude::*;
use qconvoy_app::catalog;
use qconvoy_app::connection::Connection;
use qconvoy_app::keymap::Program;
use qconvoy_gtk::indicator::Indicator;

use super::harness::*;
use super::receive_cases::{free_port, key_file};

/// The color at the center of the dot's texture, as `0xRRGGBB`.
fn dot_rgb(ind: &Indicator) -> u32 {
    let texture = ind
        .dot
        .paintable()
        .and_then(|p| p.downcast::<gdk::Texture>().ok())
        .expect("the dot shows a texture");
    let (w, h) = (texture.width() as usize, texture.height() as usize);
    let mut bits = vec![0u8; w * h * 4];
    texture.download(&mut bits, w * 4);
    // GDK_MEMORY_DEFAULT: B, G, R, A in memory; the center is opaque.
    let i = (h / 2 * w + w / 2) * 4;
    let (b, g, r) = (bits[i], bits[i + 1], bits[i + 2]);
    u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
}

/// Each channel within 8 of the other's.
fn near(a: u32, b: u32) -> bool {
    (0..3).all(|k| ((a >> (k * 8)) & 0xff).abs_diff((b >> (k * 8)) & 0xff) <= 8)
}

/// The word, the accessible label and the dot of `ind` show `state`.
fn shows(ind: &Indicator, program: Program, state: Connection, dark: bool) {
    assert_eq!(ind.state(), Some(state));
    assert_eq!(ind.word.text(), catalog::connection_word(program, state));
    assert_eq!(
        ind.word.tooltip_text().as_deref(),
        Some(catalog::connection_hint(program, state))
    );
    let painted = dot_rgb(ind);
    assert!(
        near(painted, state.rgb(dark)),
        "{state:?} dark {dark}: painted {painted:06x}, want {:06x}",
        state.rgb(dark)
    );
}

pub fn the_indicator_shows_the_controller_state() {
    let f = super::receive_cases::fixture("indicator");
    let (frame, w) = (&f.app.frame, &f.app.w);
    let dark = frame.theme.dark();
    shows(&frame.indicator, Program::Receive, Connection::Idle, dark);
    w.bind.set_text("127.0.0.1");
    w.port.set_text(&free_port().to_string());
    let key = key_file(f.dir.path());
    let landing = f.dir.path().join("in");
    frame.shell.with("test-fields", |c| {
        c.set_landing(Some(landing.clone()));
        c.set_key_file(Some(key.clone()));
    });
    assert!(pump_until(Duration::from_secs(5), || w
        .receive
        .is_sensitive()));
    w.receive.emit_clicked();
    assert!(pump_until(Duration::from_secs(5), || {
        frame.indicator.state() == Some(Connection::Up)
    }));
    shows(&frame.indicator, Program::Receive, Connection::Up, dark);
    let other = if dark { "light" } else { "dark" };
    WidgetExt::activate_action(&frame.window, "win.theme", Some(&other.to_variant())).unwrap();
    assert!(pump_until(Duration::from_secs(2), || frame.theme.dark() != dark));
    shows(&frame.indicator, Program::Receive, Connection::Up, !dark);
    w.stop.emit_clicked();
    assert!(pump_until(Duration::from_secs(10), || w
        .receive
        .is_sensitive()));
    shows(&frame.indicator, Program::Receive, Connection::Idle, !dark);
    // The theme is process-wide in GTK; the later cases start from it.
    let back = if dark { "dark" } else { "light" };
    WidgetExt::activate_action(&frame.window, "win.theme", Some(&back.to_variant())).unwrap();
    assert!(pump_until(Duration::from_secs(2), || frame.theme.dark() == dark));

    // Nothing listens on the port, so Test Connection fails.
    let s = super::send_cases::fixture("indicator-send");
    let (frame, w) = (&s.app.frame, &s.app.w);
    let dark = frame.theme.dark();
    shows(&frame.indicator, Program::Send, Connection::Idle, dark);
    w.host.set_text("127.0.0.1");
    w.port.set_text(&free_port().to_string());
    let key = key_file(s._dir.path());
    frame
        .shell
        .with("test-key", |c| c.set_key_file(Some(key.clone())));
    assert!(pump_until(Duration::from_secs(5), || w.test.is_sensitive()));
    w.test.emit_clicked();
    assert!(pump_until(Duration::from_secs(20), || {
        frame.indicator.state() == Some(Connection::Failed)
    }));
    shows(&frame.indicator, Program::Send, Connection::Failed, dark);
}
