//! `qconvoy-receive`: the Receive window over `ReceiveController`.
//!
//! [`run`] starts the program through [`frame::run`]. The window forwards
//! every input to the controller through the frame's `Shell` and renders
//! what the controller sends back through [`view::MacReceiveView`].
//! Landing times show in local time ([`MacTime`]).

use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use objc2_foundation::{NSDate, NSTimeZone};
use qconvoy_app::enablement::Enabled;
use qconvoy_app::fields::ReceiveFields;
use qconvoy_app::keymap::{CommandId, KeyForm, Program};
use qconvoy_app::palette::{Entry, Target};
use qconvoy_app::prefs::{Channel, WindowSize};
use qconvoy_app::receive::engine::CoreReceive;
use qconvoy_app::receive::{LocalTime, ReceiveController, ReceiveMsg};
use qconvoy_app::view::{Answer, AskId};
use qconvoy_app::watchdog::{Breadcrumb, Probe};
use qconvoy_app::{CloseReport, Startup};

use crate::frame::{self, Frame, FrameController, MainWindow};
use crate::lifecycle::Stop;

mod input;
mod view;
mod widgets;

pub use widgets::{COLUMNS, CONTEXT, Shown, tag};

use view::MacReceiveView;
use widgets::Widgets;

/// The Receive controller over the AppKit view.
pub type Controller = ReceiveController<MacReceiveView>;

/// Local time through Foundation's time zone, read for each date, so a
/// daylight saving change applies to the rows after it.
pub struct MacTime;

/// The civil date of `days` since 1970-01-01 (H. Hinnant's algorithm).
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// `unix` seconds shifted by `offset` seconds, as `YYYY-MM-DD HH:MM:SS`.
pub fn local_text(unix: i64, offset: i64) -> String {
    let t = unix + offset;
    let (y, m, d) = civil(t.div_euclid(86_400));
    let s = t.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}",
        s / 3600,
        s / 60 % 60,
        s % 60
    )
}

impl LocalTime for MacTime {
    fn format(&self, unix_ms: u64) -> String {
        let Ok(secs) = i64::try_from(unix_ms / 1000) else {
            return String::new();
        };
        let date = NSDate::dateWithTimeIntervalSince1970(secs as f64);
        let offset = NSTimeZone::localTimeZone().secondsFromGMTForDate(&date);
        local_text(secs, i64::try_from(offset).unwrap_or(0))
    }
}

/// The Receive window: the shared frame and the Receive controls.
pub struct App {
    /// The shared frame.
    pub frame: Rc<Frame<Controller>>,
    /// The Receive controls.
    pub w: Widgets,
}

impl MainWindow for App {
    fn launched(&self) {
        self.frame.launched();
    }

    fn close_window(&self) {
        self.frame.close_window();
    }

    fn stop(&self) -> Stop {
        self.frame.shell.stop()
    }
}

impl FrameController for Controller {
    type Msg = ReceiveMsg;

    fn handle(&mut self, msg: ReceiveMsg) {
        ReceiveController::handle(self, msg);
    }

    fn answer(&mut self, id: AskId, answer: Answer) {
        ReceiveController::answer(self, id, answer);
    }

    fn command(&mut self, id: CommandId) {
        ReceiveController::command(self, id);
    }

    fn set_update_options(&mut self, at_startup: bool, channel: Channel) {
        ReceiveController::set_update_options(self, at_startup, channel);
    }

    fn manage_profile(&mut self, index: usize, command: CommandId) {
        ReceiveController::manage_profile(self, index, command);
    }

    fn manage_state(&self, command: CommandId, index: Option<usize>) -> Enabled {
        ReceiveController::manage_state(self, command, index)
    }

    fn palette(&self, form: KeyForm) -> Vec<Entry> {
        ReceiveController::palette(self, form)
    }

    fn run_entry(&mut self, target: Target) {
        ReceiveController::run_entry(self, target);
    }

    fn switch_profile(&mut self, index: usize) {
        ReceiveController::switch_profile(self, index);
    }

    fn set_key_file(&mut self, path: Option<PathBuf>) {
        ReceiveController::set_key_file(self, path);
    }

    fn resized(&mut self, size: WindowSize) {
        ReceiveController::resized(self, size);
    }

    fn start_watchdog(
        &mut self,
        probe: Arc<Probe>,
        crumbs: Arc<Breadcrumb>,
        post: Arc<dyn Fn() + Send + Sync>,
    ) {
        ReceiveController::start_watchdog(self, probe, crumbs, post);
    }

    fn close(self, bound: Duration) -> CloseReport {
        ReceiveController::close(self, bound)
    }
}

fn label(msg: &ReceiveMsg) -> &'static str {
    match msg {
        ReceiveMsg::Busy => "msg-busy",
        ReceiveMsg::Base(_) => "msg-base",
        ReceiveMsg::KeyRead { .. } => "msg-key-read",
        ReceiveMsg::KeyWritten { .. } => "msg-key-written",
        ReceiveMsg::KeyExported(_) => "msg-key-exported",
        ReceiveMsg::Started { .. } => "msg-started",
        ReceiveMsg::Stopped { .. } => "msg-stopped",
        ReceiveMsg::Received(_) => "msg-received",
        ReceiveMsg::Transfers => "msg-transfers",
    }
}

/// Builds and shows the Receive window over `startup` and starts its
/// controller and watchdog.
pub fn build(startup: Startup<ReceiveFields>) -> Rc<App> {
    let size = startup.prefs.window;
    let install_dir = startup.settings.install_dir.clone();
    let app = Rc::new_cyclic(|weak: &std::rc::Weak<App>| {
        let run_weak = weak.clone();
        let run: Rc<dyn Fn(CommandId)> = Rc::new(move |id| {
            if let Some(app) = run_weak.upgrade() {
                app.frame.run_command(id);
            }
        });
        let frame = Frame::new(Program::Receive, install_dir, run);
        let w = Widgets::build(&frame);
        App { frame, w }
    });
    let dispatcher = app.frame.dispatcher(label);
    let view = MacReceiveView::new(Rc::downgrade(&app));
    let controller = ReceiveController::new(
        view,
        startup,
        dispatcher,
        Arc::new(CoreReceive),
        Arc::new(MacTime),
    );
    app.frame.install(controller);
    input::connect(&app);
    app.frame.set_app_icon();
    app.frame.show(size);
    app
}

/// Runs `qconvoy-receive`; the exit code is 0 after a clean quit.
pub fn run() -> ExitCode {
    frame::run(Program::Receive, build)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_text_shifts_and_formats() {
        assert_eq!(local_text(0, 0), "1970-01-01 00:00:00");
        assert_eq!(local_text(1_798_761_599, 0), "2026-12-31 23:59:59");
        assert_eq!(local_text(1_798_761_599, 3600), "2027-01-01 00:59:59");
        assert_eq!(local_text(0, -3600), "1969-12-31 23:00:00");
        assert_eq!(local_text(951_782_400, 0), "2000-02-29 00:00:00");
    }
}
