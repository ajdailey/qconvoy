//! `qconvoy-receive`: the Receive window over `ReceiveController`.
//!
//! [`run`] starts the program through [`frame::run`]. The window forwards
//! every input to the controller through the frame's `Shell` and renders
//! what the controller sends back through [`view::GtkReceiveView`]. Landing
//! times show in local time through GLib's clock ([`GlibTime`]).

use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gtk4::glib;
use gtk4::prelude::*;
use qconvoy_app::enablement::Enabled;
use qconvoy_app::fields::ReceiveFields;
use qconvoy_app::keymap::{CommandId, KeyForm, Program};
use qconvoy_app::palette::{Entry, Target};
use qconvoy_app::prefs::{Channel, WindowSize};
use qconvoy_app::receive::engine::{CoreReceive, ReceiveEngine};
use qconvoy_app::receive::{LocalTime, ReceiveController, ReceiveMsg};
use qconvoy_app::view::{Answer, AskId};
use qconvoy_app::watchdog::{Breadcrumb, Probe};
use qconvoy_app::{CloseReport, Startup};

use crate::frame::{self, Chrome, Frame, FrameController, MainWindow};
use crate::lifecycle::Stop;
use crate::menus::Actions;

mod row;
mod signals;
mod view;
mod widgets;

use view::GtkReceiveView;
use widgets::Widgets;

/// The Receive controller over the GTK view.
pub type Controller = ReceiveController<GtkReceiveView>;

/// The GTK application id; also the Wayland app id.
pub const APP_ID: &str = "io.github.ajdailey.qconvoy.Receive";

/// Local time through GLib, which reads the time zone once and caches it.
pub struct GlibTime;

impl LocalTime for GlibTime {
    fn format(&self, unix_ms: u64) -> String {
        i64::try_from(unix_ms / 1000)
            .ok()
            .and_then(|s| glib::DateTime::from_unix_local(s).ok())
            .and_then(|t| t.format("%Y-%m-%d %H:%M:%S").ok())
            .map(|t| t.to_string())
            .unwrap_or_default()
    }
}

/// The Receive window: the shared frame and the Receive widgets.
pub struct App {
    /// The shared frame.
    pub frame: Rc<Frame<Controller>>,
    /// The Receive widgets.
    pub w: Widgets,
}

impl App {
    /// The ordered quit; see [`Frame::quit`].
    pub fn quit(&self) {
        self.frame.quit();
    }

    /// True once the ordered quit ran.
    pub fn quitting(&self) -> bool {
        self.frame.quitting()
    }
}

impl MainWindow for App {
    fn window(&self) -> &gtk4::ApplicationWindow {
        &self.frame.window
    }

    fn quit(&self) {
        self.frame.quit();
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

    fn set_key_file(&mut self, path: Option<PathBuf>) {
        ReceiveController::set_key_file(self, path);
    }

    fn run_entry(&mut self, target: Target) {
        ReceiveController::run_entry(self, target);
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

/// Builds the Receive window for `gtk_app` over `startup` and starts its
/// controller and watchdog. The window is not shown yet.
pub fn build(gtk_app: &gtk4::Application, startup: Startup<ReceiveFields>) -> Rc<App> {
    build_with(gtk_app, startup, Arc::new(CoreReceive), Arc::new(GlibTime))
}

/// [`build`] with the controller receiving through `engine` and formatting
/// landing times with `clock`.
pub fn build_with(
    gtk_app: &gtk4::Application,
    startup: Startup<ReceiveFields>,
    engine: Arc<dyn ReceiveEngine>,
    clock: Arc<dyn LocalTime>,
) -> Rc<App> {
    crate::icons::register_app_icons();
    let size = startup.prefs.window;
    let install_dir = startup.settings.install_dir.clone();
    let app = Rc::new_cyclic(|weak: &std::rc::Weak<App>| {
        let run_weak = weak.clone();
        let run: Rc<dyn Fn(CommandId)> = Rc::new(move |id| {
            if let Some(app) = run_weak.upgrade() {
                app.frame.run_command(id);
            }
        });
        let chrome = Chrome::build(gtk_app, Program::Receive, Rc::clone(&run));
        let frame = Frame::new(Program::Receive, &chrome, install_dir, run);
        let w = Widgets::build(&chrome);
        App { frame, w }
    });
    if let Some(size) = size {
        app.frame.window.set_default_size(
            i32::try_from(size.width).unwrap_or(900),
            i32::try_from(size.height).unwrap_or(640),
        );
    }
    Actions::accelerators(Program::Receive, gtk_app, &app.frame.window);
    let dispatcher = app.frame.dispatcher(label);
    let view = GtkReceiveView::new(Rc::downgrade(&app));
    let controller = ReceiveController::new(view, startup, dispatcher, engine, clock);
    app.frame.install(controller);
    signals::connect(&app);
    app
}

/// Runs `qconvoy-receive`; the exit code is 0 after a clean quit.
pub fn run() -> ExitCode {
    frame::run(Program::Receive, APP_ID, build)
}
