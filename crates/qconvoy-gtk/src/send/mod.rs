//! `qconvoy-send`: the Send window over `SendController`.
//!
//! [`run`] starts the program through [`frame::run`]. The window forwards
//! every input to the controller through the frame's `Shell` and renders
//! what the controller sends back through [`view::GtkSendView`].

use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gtk4::prelude::*;

use qconvoy_app::enablement::Enabled;
use qconvoy_app::fields::SendFields;
use qconvoy_app::keymap::{CommandId, KeyForm, Program};
use qconvoy_app::palette::{Entry, Target};
use qconvoy_app::prefs::{Channel, WindowSize};
use qconvoy_app::send::engine::{CoreSend, SendEngine};
use qconvoy_app::send::{SendController, SendMsg};
use qconvoy_app::view::{Answer, AskId};
use qconvoy_app::watchdog::{Breadcrumb, Probe};
use qconvoy_app::{CloseReport, Startup};

use crate::frame::{self, Chrome, Frame, FrameController, MainWindow};
use crate::lifecycle::Stop;
use crate::menus::Actions;

pub mod drag;
mod held;
mod row;
mod signals;
mod view;
mod widgets;

use view::GtkSendView;
use widgets::Widgets;

/// The Send controller over the GTK view.
pub type Controller = SendController<GtkSendView>;

/// The GTK application id; also the Wayland app id.
pub const APP_ID: &str = "io.github.ajdailey.qconvoy.Send";

/// The Send window: the shared frame and the Send widgets.
pub struct App {
    /// The shared frame.
    pub frame: Rc<Frame<Controller>>,
    /// The Send widgets.
    pub w: Widgets,
    /// The row drag state.
    pub drag: drag::Drag,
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
    type Msg = SendMsg;

    fn handle(&mut self, msg: SendMsg) {
        SendController::handle(self, msg);
    }

    fn answer(&mut self, id: AskId, answer: Answer) {
        SendController::answer(self, id, answer);
    }

    fn command(&mut self, id: CommandId) {
        SendController::command(self, id);
    }

    fn set_update_options(&mut self, at_startup: bool, channel: Channel) {
        SendController::set_update_options(self, at_startup, channel);
    }

    fn manage_profile(&mut self, index: usize, command: CommandId) {
        SendController::manage_profile(self, index, command);
    }

    fn manage_state(&self, command: CommandId, index: Option<usize>) -> Enabled {
        SendController::manage_state(self, command, index)
    }

    fn palette(&self, form: KeyForm) -> Vec<Entry> {
        SendController::palette(self, form)
    }

    fn set_key_file(&mut self, path: Option<PathBuf>) {
        SendController::set_key_file(self, path);
    }

    fn run_entry(&mut self, target: Target) {
        SendController::run_entry(self, target);
    }

    fn resized(&mut self, size: WindowSize) {
        SendController::resized(self, size);
    }

    fn start_watchdog(
        &mut self,
        probe: Arc<Probe>,
        crumbs: Arc<Breadcrumb>,
        post: Arc<dyn Fn() + Send + Sync>,
    ) {
        SendController::start_watchdog(self, probe, crumbs, post);
    }

    fn close(self, bound: Duration) -> CloseReport {
        SendController::close(self, bound)
    }
}

fn label(msg: &SendMsg) -> &'static str {
    match msg {
        SendMsg::Busy => "msg-busy",
        SendMsg::Base(_) => "msg-base",
        SendMsg::Added { .. } => "msg-added",
        SendMsg::KeyRead { .. } => "msg-key-read",
        SendMsg::KeyText(_) => "msg-key-text",
        SendMsg::KeyWritten { .. } => "msg-key-written",
        SendMsg::Tested { .. } => "msg-tested",
        SendMsg::Claimed { .. } => "msg-claimed",
        SendMsg::Progress { .. } => "msg-progress",
        SendMsg::Finished { .. } => "msg-finished",
        SendMsg::SessionEnded { .. } => "msg-session-ended",
        SendMsg::CliExported(_) => "msg-cli-exported",
    }
}

/// Runs `id`: Queue Text reads the Text tab here, every other command goes
/// through the frame.
pub fn run_command(app: &Rc<App>, id: CommandId) {
    if id == CommandId::QueueText && !app.quitting() {
        let text = app.w.text();
        app.frame.shell.with("queue-text", |c| c.queue_text(text));
    } else {
        app.frame.run_command(id);
    }
}

/// Builds the Send window for `gtk_app` over `startup` and starts its
/// controller and watchdog. The window is not shown yet.
pub fn build(gtk_app: &gtk4::Application, startup: Startup<SendFields>) -> Rc<App> {
    build_with(gtk_app, startup, Arc::new(CoreSend))
}

/// [`build`] with the controller delivering through `engine`.
pub fn build_with(
    gtk_app: &gtk4::Application,
    startup: Startup<SendFields>,
    engine: Arc<dyn SendEngine>,
) -> Rc<App> {
    crate::icons::register_app_icons();
    let size = startup.prefs.window;
    let install_dir = startup.settings.install_dir.clone();
    let app = Rc::new_cyclic(|weak: &std::rc::Weak<App>| {
        let run_weak = weak.clone();
        let run: Rc<dyn Fn(CommandId)> = Rc::new(move |id| {
            if let Some(app) = run_weak.upgrade() {
                run_command(&app, id);
            }
        });
        let chrome = Chrome::build(gtk_app, Program::Send, Rc::clone(&run));
        let frame = Frame::new(Program::Send, &chrome, install_dir, run);
        let drag = drag::Drag::default();
        let w = Widgets::build(&chrome, &drag);
        App { frame, w, drag }
    });
    if let Some(size) = size {
        app.frame.window.set_default_size(
            i32::try_from(size.width).unwrap_or(900),
            i32::try_from(size.height).unwrap_or(640),
        );
    }
    Actions::accelerators(Program::Send, gtk_app, &app.frame.window);
    let dispatcher = app.frame.dispatcher(label);
    let view = GtkSendView::new(Rc::downgrade(&app));
    let controller = SendController::new(view, startup, dispatcher, engine);
    app.frame.install(controller);
    signals::connect(&app);
    app
}

/// Runs `qconvoy-send`; the exit code is 0 after a clean quit.
pub fn run() -> ExitCode {
    frame::run(Program::Send, APP_ID, build)
}
