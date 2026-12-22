//! `qconvoy-receive`: the Receive window over `ReceiveController`.
//!
//! [`run`] starts the program through [`frame::run`]. The window forwards
//! every input to the controller through the frame's `Shell` and renders
//! what the controller sends back through [`view::WinReceiveView`]. Landing
//! times show in local time through Windows' time zone ([`WinTime`]). A key
//! file dropped on the key field is read as the key file
//! ([`crate::keydrop::KeyDrop`]).

use std::cell::{Cell, Ref, RefCell};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;

use qconvoy_app::tasks::CancelToken;
use std::time::Duration;

use qconvoy_app::enablement::Enabled;
use qconvoy_app::fields::ReceiveFields;
use qconvoy_app::keymap::{CommandId, KeyForm, Program};
use qconvoy_app::palette::{Entry, Target};
use qconvoy_app::prefs::{Channel, WindowSize};
use qconvoy_app::receive::engine::{CoreReceive, ReceiveEngine};
use qconvoy_app::receive::{LocalTime, ReceiveControl, ReceiveController, ReceiveMsg};
use qconvoy_app::view::{Answer, AskId};
use qconvoy_app::watchdog::{Breadcrumb, Probe};
use qconvoy_app::{CloseReport, Startup};

use crate::form::Late;
use crate::frame::{self, Frame, FrameController, MainWindow};
use crate::keydrop::KeyDrop;
use crate::menus;
use crate::shell::Stop;
use crate::sys::window::{self, Accel};
use crate::sys::{Event, Handler, Hwnd, Notify, process};
use crate::sys::{controls, droptarget};

mod layout;
pub(crate) mod view;
mod widgets;

pub use view::WinReceiveView;
pub use widgets::{CONTEXT, Widgets};

/// The Receive controller over the Win32 view.
pub type Controller = ReceiveController<WinReceiveView>;

/// Local time through Windows' time zone rules.
pub struct WinTime;

impl LocalTime for WinTime {
    fn format(&self, unix_ms: u64) -> String {
        process::local_time(unix_ms)
    }
}

/// One Received log row as the table shows it.
pub struct Row {
    /// The row's id.
    pub id: u64,
    /// Time, landed name, size, sender: the four columns.
    pub cells: [String; 4],
}

/// The Receive window: the shared frame, the Receive controls and the
/// table's rows.
pub struct App {
    /// The shared frame.
    pub frame: Rc<Frame<Controller>>,
    /// The Receive controls.
    pub w: Widgets,
    /// The Received log rows in id order.
    pub rows: RefCell<VecDeque<Row>>,
    /// The ids last reported selected.
    pub selected: RefCell<Vec<u64>>,
    selection_due: Cell<bool>,
    staging_set: Cell<bool>,
    staging_field: Cell<Enabled>,
    me: RefCell<std::rc::Weak<App>>,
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

    fn switch_profile(&mut self, index: usize) {
        ReceiveController::switch_profile(self, index);
    }

    fn set_key_file(&mut self, path: Option<PathBuf>) {
        ReceiveController::set_key_file(self, path);
    }

    fn palette(&self, form: KeyForm) -> Vec<Entry> {
        ReceiveController::palette(self, form)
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

    fn start_view_render(&mut self, work: Box<dyn FnOnce(&CancelToken) + Send>) {
        ReceiveController::start_view_render(self, work);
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

const VK_BACK: u16 = 0x08;
const VK_DELETE: u16 = 0x2E;

impl App {
    /// The ordered quit; see [`Frame::quit`].
    pub fn quit(&self) {
        self.frame.quit();
    }

    /// Runs `id` as a menu item, button or palette row does.
    pub fn run_command(&self, id: CommandId) {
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
        if !self.selection_due.replace(false) {
            return;
        }
        let ids: Vec<u64> = {
            let rows = self.rows.borrow();
            controls::selected_rows(self.w.table)
                .iter()
                .filter_map(|i| rows.get(*i).map(|r| r.id))
                .collect()
        };
        *self.selected.borrow_mut() = ids.clone();
        self.frame.shell.with("select-received", |c| c.select(&ids));
    }

    /// Reports the table's selection to the controller from a later loop
    /// turn; one report covers a burst of changes.
    fn selection_changed(self: &Rc<Self>) {
        if self.selection_due.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self);
        self.frame.defer(
            "select-received",
            Box::new(move || {
                if let Some(app) = weak.upgrade() {
                    app.report_selection();
                }
            }),
        );
    }

    /// The row position of `id`.
    pub fn position(&self, id: u64) -> Option<usize> {
        self.rows.borrow().binary_search_by_key(&id, |r| r.id).ok()
    }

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

    fn control_command(self: &Rc<Self>, control: Hwnd, code: u16) -> Option<isize> {
        let w = &self.w;
        let shell = &self.frame.shell;
        if control == w.bind && code == controls::EDIT_CHANGED {
            let text = w.bind.text();
            shell.with("bind-changed", |c| c.set_bind(&text));
        } else if control == w.port && code == controls::EDIT_CHANGED {
            let text = w.port.text();
            shell.with("port-changed", |c| c.set_port(&text));
        } else if control == w.allow && code == controls::EDIT_CHANGED {
            let text = w.allow.text();
            shell.with("allow-changed", |c| c.set_allow(&text));
        } else if code != controls::CLICKED {
            return None;
        } else if let Some(field) = [
            (w.browse_landing, ReceiveControl::BrowseLanding),
            (w.browse_staging, ReceiveControl::BrowseStaging),
            (w.browse_key, ReceiveControl::BrowseKey),
        ]
        .iter()
        .find(|(b, _)| *b == control)
        .map(|(_, f)| *f)
        {
            shell.with("browse", |c| c.browse(field));
        } else if control == w.staging_reset {
            shell.with("reset-staging", |c| c.set_staging(None));
        } else {
            let id = [
                (w.generate_key, CommandId::GenerateKey),
                (w.export_key, CommandId::ExportKey),
                (w.show_in_folder, CommandId::ShowInFolder),
                (w.copy_path, CommandId::CopyPath),
                (w.remove, CommandId::RemoveFromLog),
                (w.receive, CommandId::Receive),
                (w.stop, CommandId::Stop),
                (w.at_startup, CommandId::ReceiveAtStartup),
            ]
            .iter()
            .find(|(b, _)| *b == control)
            .map(|(_, id)| *id)?;
            self.run_command(id);
        }
        Some(0)
    }
}

impl Handler for App {
    fn event(&self, hwnd: Hwnd, event: Event<'_>) -> Option<isize> {
        // The window owns this handler; the frame's methods take an Rc.
        let me = self.me()?;
        match event {
            Event::Size => {
                let (w, h) = hwnd.client_size();
                self.frame
                    .shell
                    .run("layout", || self.w.layout(&self.frame, w, h));
                Some(0)
            }
            Event::MinSize => {
                let (w, h) = self.w.min_size(&self.frame);
                Some(window::min_size(w, h))
            }
            Event::Command { control, code, .. }
                if !control.is_none()
                    && control != self.frame.profiles
                    && control != self.frame.warning =>
            {
                me.control_command(control, code)
            }
            Event::Notify { from, what } if from == self.w.table => match what {
                Notify::ListText {
                    item,
                    column,
                    mut slot,
                } => {
                    if let Some(text) = self
                        .rows
                        .borrow()
                        .get(item)
                        .and_then(|r| r.cells.get(column))
                    {
                        slot.set(text);
                    }
                    Some(0)
                }
                Notify::ListSelection => {
                    me.selection_changed();
                    Some(0)
                }
                _ => None,
            },
            Event::Key { from, vk, mods } if from == self.w.table => {
                if mods.ctrl && !mods.shift && !mods.alt && vk == u16::from(b'A') {
                    controls::select_all_rows(self.w.table);
                    return Some(0);
                }
                let id = menus::table_command(
                    &self.frame.commands,
                    vk,
                    mods.ctrl,
                    mods.shift,
                    mods.alt,
                )?;
                self.run_command(id);
                Some(0)
            }
            Event::Key { from, vk, mods }
                if from == self.w.staging
                    && (vk == VK_DELETE || vk == VK_BACK)
                    && !mods.ctrl
                    && !mods.alt =>
            {
                self.frame
                    .shell
                    .with("reset-staging", |c| c.set_staging(None));
                Some(0)
            }
            Event::ContextMenu { from, at } if from == self.w.table => {
                self.table_menu(at);
                Some(0)
            }
            Event::Destroy => {
                droptarget::revoke(self.w.key);
                self.frame.event(hwnd, Event::Destroy)
            }
            other => self.frame.event(hwnd, other),
        }
    }
}

impl App {
    fn me(&self) -> Option<Rc<App>> {
        self.me.borrow().upgrade()
    }
}

/// Options for [`build`]; tests replace the engine.
pub struct Options {
    /// The receiver engine.
    pub engine: Arc<dyn ReceiveEngine>,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            engine: Arc::new(CoreReceive),
        }
    }
}

/// Builds the Receive window over `startup` and starts its controller and
/// watchdog. The window is not shown yet.
pub fn build_with(startup: Startup<ReceiveFields>, options: Options) -> Rc<App> {
    process::init();
    let late = Rc::new(Late::default());
    let size = startup.prefs.window;
    let theme = startup.prefs.theme;
    let install_dir = startup.settings.install_dir.clone();
    let hwnd = window::create(
        window::Kind::Main,
        Hwnd::NONE,
        qconvoy_app::catalog::text(qconvoy_app::catalog::Text::ReceiveTitle),
        900,
        640,
        late.clone(),
    );
    let frame = Frame::new(Program::Receive, hwnd, theme, install_dir);
    let w = Widgets::build(&frame);
    let app = Rc::new(App {
        frame,
        w,
        rows: RefCell::new(VecDeque::new()),
        selected: RefCell::new(Vec::new()),
        selection_due: Cell::new(false),
        staging_set: Cell::new(false),
        staging_field: Cell::new(Ok(())),
        me: RefCell::new(std::rc::Weak::new()),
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
        None => hwnd.set_client_size(scale(900), scale(640)),
    }
    hwnd.fit_to_work_area();
    crate::theme::apply(hwnd, app.frame.dark());
    let key = KeyDrop::new(&app.frame, app.w.key);
    if let Err(e) = droptarget::register(app.w.key, key) {
        log::warn!("drop target not registered: {e}");
    }
    let dispatcher = app.frame.dispatcher();
    let view = WinReceiveView::new(Rc::downgrade(&app));
    let controller =
        ReceiveController::new(view, startup, dispatcher, options.engine, Arc::new(WinTime));
    app.frame.install(controller);
    window::relayout(hwnd);
    app.frame.start_watchdog_after_first_paint();
    app
}

/// [`build_with`] the core receiver.
pub fn build(startup: Startup<ReceiveFields>) -> Rc<App> {
    build_with(startup, Options::default())
}

/// Runs `qconvoy-receive`; the exit code is 0 after a clean quit.
pub fn run() -> ExitCode {
    frame::run(Program::Receive, build)
}
