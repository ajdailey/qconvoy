//! `qconvoy-send`: the Send window over `SendController`.
//!
//! [`run`] starts the program through [`frame::run`]. The window forwards
//! every input to the controller through the frame's `Shell` and renders
//! what the controller sends back through [`view::WinSendView`].

use std::cell::{Cell, Ref, RefCell};
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use qconvoy_app::tasks::CancelToken;
use std::time::Duration;

use qconvoy_app::enablement::Enabled;
use qconvoy_app::fields::SendFields;
use qconvoy_app::keymap::{CommandId, KeyForm, Program};
use qconvoy_app::palette::{Entry, Target};
use qconvoy_app::prefs::{Channel, WindowSize};
use qconvoy_app::send::change::Rows;
use qconvoy_app::send::engine::{CoreSend, SendEngine};
use qconvoy_app::send::{RowView, SendController, SendMsg};
use qconvoy_app::view::{Answer, AskId};
use qconvoy_app::watchdog::{Breadcrumb, Probe};
use qconvoy_app::{CloseReport, Startup};

use crate::form::Late;
use crate::frame::{self, Frame, FrameController, MainWindow};
use crate::menus;
use crate::shell::Stop;
use crate::sys::window::{self, Accel};
use crate::sys::{Hwnd, controls, droptarget, process};

pub mod drag;
mod input;
mod layout;
mod view;
mod widgets;

pub use view::WinSendView;
pub use widgets::{CONTEXT, Widgets};

/// The Send controller over the Win32 view.
pub type Controller = SendController<WinSendView>;

/// The Send window: the shared frame, the Send controls and the table's
/// rows.
pub struct App {
    /// The shared frame.
    pub frame: Rc<Frame<Controller>>,
    /// The Send controls.
    pub w: Widgets,
    /// The Send table rows in send order, as the controller rendered them.
    pub rows: RefCell<Rows<RowView>>,
    /// The row drag and the drop line.
    pub drag: drag::Drag,
    selection_due: Cell<bool>,
    me: RefCell<Weak<App>>,
}

impl MainWindow for App {
    fn window(&self) -> Hwnd {
        self.frame.window
    }

    fn accel(&self) -> Ref<'_, Option<Accel>> {
        self.frame.accel()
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

    fn switch_profile(&mut self, index: usize) {
        SendController::switch_profile(self, index);
    }

    fn set_key_file(&mut self, path: Option<PathBuf>) {
        SendController::set_key_file(self, path);
    }

    fn palette(&self, form: KeyForm) -> Vec<Entry> {
        SendController::palette(self, form)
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

    fn start_view_render(&mut self, work: Box<dyn FnOnce(&CancelToken) + Send>) {
        SendController::start_view_render(self, work);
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

impl App {
    /// The ordered quit; see [`Frame::quit`].
    pub fn quit(&self) {
        self.frame.quit();
    }

    /// Runs `id` as a menu item, button or palette row does; Queue Text
    /// reads the Text tab here.
    pub fn run_command(&self, id: CommandId) {
        if id == CommandId::QueueText {
            if !self.frame.quitting() {
                let text = self.w.text.text();
                self.frame.shell.with("queue-text", |c| c.queue_text(text));
            }
            return;
        }
        let table = self.w.table;
        self.frame.run_frame_command(id, &|focused| {
            if focused == table {
                controls::select_all_rows(table);
                true
            } else {
                false
            }
        });
    }

    /// Reports the table's selection to the controller now, when a report
    /// is due.
    fn report_selection(&self) {
        if self.selection_due.replace(false) {
            let rows = controls::selected_rows(self.w.table);
            self.frame.shell.with("select-rows", |c| c.select(&rows));
        }
    }

    /// Reports the table's selection to the controller from a later loop
    /// turn; one report covers a burst of changes.
    fn selection_changed(&self) {
        if self.selection_due.replace(true) {
            return;
        }
        let weak = self.me.borrow().clone();
        self.frame.defer(
            "select-rows",
            Box::new(move || {
                if let Some(app) = weak.upgrade() {
                    app.report_selection();
                }
            }),
        );
    }

    /// Opens the table's menu at the screen point `at`, or below the focused
    /// row for the keyboard.
    fn table_menu(&self, at: Option<(i32, i32)>) {
        self.report_selection();
        let (x, y) = at.unwrap_or_else(|| {
            let t = self.w.table;
            let r = controls::focused_row(t).and_then(|row| controls::row_rect(t, row));
            match r {
                Some(r) => t.to_screen(r.x, r.y.saturating_add(r.h)),
                None => t.to_screen(0, 0),
            }
        });
        let states = self.frame.states();
        let icons = self.frame.current.icons();
        let menu = menus::context(&self.frame.commands, &CONTEXT, &states, &icons);
        if let Some(id) = menu
            .track(self.frame.window, x, y)
            .and_then(|m| self.frame.commands.command(m))
        {
            self.run_command(id);
        }
    }

    /// The text of row `row`'s cell in `column`: name, size, status,
    /// progress. Formatted when the list asks, for the rows it shows.
    pub fn cell(&self, row: usize, column: usize) -> Option<String> {
        let rows = self.rows.borrow();
        let r = rows.get(row)?;
        Some(match column {
            0 => r.name.clone(),
            1 => qconvoy_app::catalog::size_text(r.size),
            2 => r.status.clone(),
            drag::PROGRESS => r
                .progress
                .map(|(done, total)| qconvoy_app::catalog::progress_text(done, total))
                .unwrap_or_default(),
            _ => return None,
        })
    }

    fn me(&self) -> Option<Rc<App>> {
        self.me.borrow().upgrade()
    }
}

/// Options for [`build_with`]; tests replace the engine.
pub struct Options {
    /// The sender engine.
    pub engine: Arc<dyn SendEngine>,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            engine: Arc::new(CoreSend),
        }
    }
}

/// Builds the Send window over `startup` and starts its controller and
/// watchdog. The window is not shown yet.
pub fn build_with(startup: Startup<SendFields>, options: Options) -> Rc<App> {
    process::init();
    let late = Rc::new(Late::default());
    let size = startup.prefs.window;
    let theme = startup.prefs.theme;
    let install_dir = startup.settings.install_dir.clone();
    let hwnd = window::create(
        window::Kind::Main,
        Hwnd::NONE,
        qconvoy_app::catalog::text(qconvoy_app::catalog::Text::SendTitle),
        900,
        700,
        late.clone(),
    );
    let frame = Frame::new(Program::Send, hwnd, theme, install_dir);
    let w = Widgets::build(&frame);
    let app = Rc::new(App {
        frame,
        w,
        rows: RefCell::new(Vec::new()),
        drag: drag::Drag::default(),
        selection_due: Cell::new(false),
        me: RefCell::new(Weak::new()),
    });
    *app.me.borrow_mut() = Rc::downgrade(&app);
    late.set(app.clone());
    let weak = Rc::downgrade(&app);
    app.frame.set_runner(
        Rc::new(move |id| {
            if let Some(app) = weak.upgrade() {
                app.run_command(id);
            }
        }),
        label,
    );
    let weak = Rc::downgrade(&app);
    *app.frame.on_rebuild.borrow_mut() = Some(Rc::new(move || {
        if let Some(app) = weak.upgrade() {
            app.w.set_icons(&app.frame);
        }
    }));
    let dpi = hwnd.dpi();
    let scale = |logical: u32| crate::frame::dip::to_physical(logical, dpi);
    match size {
        Some(s) => hwnd.set_client_size(scale(s.width), scale(s.height)),
        None => hwnd.set_client_size(scale(900), scale(700)),
    }
    hwnd.fit_to_work_area();
    crate::theme::apply(hwnd, app.frame.dark());
    for (target, handler) in drag::targets(&app) {
        if let Err(e) = droptarget::register(target, handler) {
            log::warn!("drop target not registered: {e}");
        }
    }
    let dispatcher = app.frame.dispatcher();
    let view = WinSendView::new(Rc::downgrade(&app));
    let controller = SendController::new(view, startup, dispatcher, options.engine);
    app.frame.install(controller);
    window::relayout(hwnd);
    app.frame.start_watchdog_after_first_paint();
    app
}

/// [`build_with`] the core sender.
pub fn build(startup: Startup<SendFields>) -> Rc<App> {
    build_with(startup, Options::default())
}

/// Runs `qconvoy-send`; the exit code is 0 after a clean quit.
pub fn run() -> ExitCode {
    frame::run(Program::Send, build)
}
