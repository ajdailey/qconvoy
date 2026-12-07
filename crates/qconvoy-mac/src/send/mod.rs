//! `qconvoy-send`: the Send window over `SendController`.
//!
//! [`run`] starts the program through [`frame::run`]. The window forwards
//! every input to the controller through the frame's `Shell` and renders
//! what the controller sends back through [`view::MacSendView`].

use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use qconvoy_app::enablement::Enabled;
use qconvoy_app::fields::SendFields;
use qconvoy_app::keymap::{CommandId, KeyForm, Program};
use qconvoy_app::palette::{Entry, Target};
use qconvoy_app::prefs::{Channel, WindowSize};
use qconvoy_app::send::engine::CoreSend;
use qconvoy_app::send::{SendController, SendMsg};
use qconvoy_app::view::{Answer, AskId};
use qconvoy_app::watchdog::{Breadcrumb, Probe};
use qconvoy_app::{CloseReport, Startup};

use crate::frame::{self, Frame, FrameController, MainWindow};
use crate::lifecycle::Stop;

mod input;
mod layout;
mod view;
mod widgets;

pub use input::drop_on_table;
pub use widgets::{COLUMNS, CONTEXT, PROGRESS, tag};

use view::MacSendView;
use widgets::Widgets;

/// The Send controller over the AppKit view.
pub type Controller = SendController<MacSendView>;

/// The Send window: the shared frame and the Send controls.
pub struct App {
    /// The shared frame.
    pub frame: Rc<Frame<Controller>>,
    /// The Send controls.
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

    fn run_entry(&mut self, target: Target) {
        SendController::run_entry(self, target);
    }

    fn switch_profile(&mut self, index: usize) {
        SendController::switch_profile(self, index);
    }

    fn set_key_file(&mut self, path: Option<PathBuf>) {
        SendController::set_key_file(self, path);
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
pub fn run_command(app: &App, id: CommandId) {
    if id == CommandId::QueueText && !app.frame.quitting() {
        let text = app.w.text();
        app.frame.shell.with("queue-text", |c| c.queue_text(text));
    } else {
        app.frame.run_command(id);
    }
}

/// Builds and shows the Send window over `startup` and starts its
/// controller and watchdog.
pub fn build(startup: Startup<SendFields>) -> Rc<App> {
    let size = startup.prefs.window;
    let install_dir = startup.settings.install_dir.clone();
    let app = Rc::new_cyclic(|weak: &std::rc::Weak<App>| {
        let run_weak = weak.clone();
        let run: Rc<dyn Fn(CommandId)> = Rc::new(move |id| {
            if let Some(app) = run_weak.upgrade() {
                run_command(&app, id);
            }
        });
        let frame = Frame::new(Program::Send, install_dir, run);
        let w = Widgets::build(&frame);
        App { frame, w }
    });
    let dispatcher = app.frame.dispatcher(label);
    let view = MacSendView::new(Rc::downgrade(&app));
    let controller = SendController::new(view, startup, dispatcher, Arc::new(CoreSend));
    app.frame.install(controller);
    input::connect(&app);
    app.frame.set_app_icon();
    app.frame.show(size);
    app
}

/// Runs `qconvoy-send`; the exit code is 0 after a clean quit.
pub fn run() -> ExitCode {
    frame::run(Program::Send, build)
}
