//! The Win32 connection indicator: the word, its accessible name and the
//! dot's painted color follow the controller, in Light and Dark.

use std::time::Duration;

use qconvoy_app::catalog;
use qconvoy_app::connection::Connection;
use qconvoy_app::keymap::{CommandId, Program};
use qconvoy_win::frame::{Frame, FrameController};
use qconvoy_win::sys::{controls, gdi, theme};

use super::harness::*;

pub const CASES: [(&str, fn()); 1] = [(
    "the_indicator_shows_the_controller_state",
    the_indicator_shows_the_controller_state,
)];

/// The color painted at the dot's center, as `0xRRGGBB`.
fn dot_rgb<C: FrameController>(frame: &Frame<C>) -> u32 {
    let (w, _, bits) = gdi::print_window(frame.window).unwrap();
    let (win, dot) = (
        frame.window.window_rect(),
        frame.indicator.dot.window_rect(),
    );
    let x = dot.x - win.x + dot.w / 2;
    let y = dot.y - win.y + dot.h / 2;
    let i = ((y * w + x) * 4) as usize;
    let (b, g, r) = (bits[i], bits[i + 1], bits[i + 2]);
    u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
}

/// Each channel within 8 of the other's.
fn near(a: u32, b: u32) -> bool {
    (0..3).all(|k| ((a >> (k * 8)) & 0xff).abs_diff((b >> (k * 8)) & 0xff) <= 8)
}

/// `Ok` when the word, the accessible name and the dot of `frame` show
/// `state`.
fn shows<C: FrameController>(
    frame: &Frame<C>,
    program: Program,
    state: Connection,
    dark: bool,
) -> Result<(), String> {
    let ind = &frame.indicator;
    let at = format!("{state:?} dark {dark}");
    if ind.state() != Some(state) {
        return Err(format!("{at}: indicator state {:?}", ind.state()));
    }
    let word = ind.word.text();
    if word != catalog::connection_word(program, state) {
        return Err(format!("{at}: word {word:?}"));
    }
    let name = theme::accessible_name(ind.word);
    if name.as_deref() != Some(catalog::connection_name(program, state).as_str()) {
        return Err(format!("{at}: accessible name {name:?}"));
    }
    let painted = dot_rgb(frame);
    if !near(painted, state.rgb(dark)) {
        return Err(format!(
            "{at}: painted {painted:06x}, want {:06x}",
            state.rgb(dark)
        ));
    }
    Ok(())
}

fn the_indicator_shows_the_controller_state() {
    let f = fixture("indicator");
    let (frame, w) = (&f.app.frame, &f.app.w);
    wait_for(|| shows(frame, Program::Receive, Connection::Idle, false));
    w.bind.set_text("127.0.0.1");
    w.port.set_text(&free_port().to_string());
    let landing = f.dir.path().join("in");
    let key = key_file(f.dir.path());
    frame.shell.with("test-fields", |c| {
        c.set_landing(Some(landing.clone()));
        c.set_key_file(Some(key.clone()));
    });
    assert!(pump_until(Duration::from_secs(5), || w.receive.enabled()));
    controls::click(w.receive);
    assert!(pump_until(Duration::from_secs(5), || {
        frame.indicator.state() == Some(Connection::Up)
    }));
    wait_for(|| shows(frame, Program::Receive, Connection::Up, false));
    f.app.run_command(CommandId::ThemeDark);
    wait_for(|| shows(frame, Program::Receive, Connection::Up, true));
    controls::click(w.stop);
    assert!(pump_until(Duration::from_secs(10), || w.receive.enabled()));
    wait_for(|| shows(frame, Program::Receive, Connection::Idle, true));

    // Nothing listens on the port, so Test Connection fails.
    let s = send_fixture("indicator-send");
    let (frame, w) = (&s.app.frame, &s.app.w);
    wait_for(|| shows(frame, Program::Send, Connection::Idle, false));
    w.host.set_text("127.0.0.1");
    w.port.set_text(&free_port().to_string());
    let key = key_file(s.dir.path());
    frame
        .shell
        .with("test-key", |c| c.set_key_file(Some(key.clone())));
    assert!(pump_until(Duration::from_secs(5), || w.test.enabled()));
    controls::click(w.test);
    assert!(pump_until(Duration::from_secs(20), || {
        frame.indicator.state() == Some(Connection::Failed)
    }));
    wait_for(|| shows(frame, Program::Send, Connection::Failed, false));
}
