//! What both program windows share: the menu bar, accelerators, profile
//! switcher, fingerprint and status line; [`Frame`], which carries out
//! every `WindowView` call and the commands that act on the window; the
//! window messages both handle; the ordered quit; and the program startup
//! [`run`].
//!
//! Each program's window implements [`Handler`], handles its own controls'
//! messages and passes the rest to [`Frame::event`]. Work a controller call
//! starts on the window (a dialog) is deferred to a later loop turn through
//! [`Frame::defer`], so it never runs inside the controller call that caused
//! it; the window's close posts `WM_CLOSE`.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use log::warn;
use qconvoy_app::CloseReport;
use qconvoy_app::catalog;
use qconvoy_app::enablement::Enabled;
use qconvoy_app::keymap::{CommandId, KeyForm, Program};
use qconvoy_app::labels::{self, Control};
use qconvoy_app::logs;
use qconvoy_app::palette::{Entry, Target};
use qconvoy_app::parts;
use qconvoy_app::prefs::{Channel, Theme, WindowSize};
use qconvoy_app::view::{Answer, AskId};
use qconvoy_app::watchdog::{Breadcrumb, Probe};

use crate::dispatch::{Wake, WinDispatcher};
use crate::form::Look;
use crate::icons::{self, Icons, Rendered};
use crate::indicator::Indicator;
use crate::layout::Metrics;
use crate::menus::{self, Commands};
use crate::shell::Shell;
use crate::sys::Hwnd;
use crate::sys::controls::{self, Kind, Tips};
use crate::sys::gdi::{self, Font, Icon as HIcon};
use crate::sys::window::{self, Accel};
use crate::theme::{self, Current, Palette};
use qconvoy_app::tasks::CancelToken;

mod commands;
pub mod dip;
mod events;
mod prerender;
mod run;
mod view;

pub use commands::{Handler as CommandHandler, handler};
pub use events::close_report;
pub use run::{ErrorBox, MainWindow, Notice, run, runtime, start};

/// The controller calls the shared frame makes; each program's controller
/// implements it by passing the call on.
pub trait FrameController: 'static {
    /// The worker message type.
    type Msg: Send + 'static;
    /// Applies a worker result.
    fn handle(&mut self, msg: Self::Msg);
    /// Answers a dialog.
    fn answer(&mut self, id: AskId, answer: Answer);
    /// Runs a command; a disabled one does nothing.
    fn command(&mut self, id: CommandId);
    /// The update dialog's options changed.
    fn set_update_options(&mut self, at_startup: bool, channel: Channel);
    /// Runs a Manage Profiles button.
    fn manage_profile(&mut self, index: usize, command: CommandId);
    /// The enabled state of a Manage Profiles button.
    fn manage_state(&self, command: CommandId, index: Option<usize>) -> Enabled;
    /// Switches profile; asks first when the program needs to.
    fn switch_profile(&mut self, index: usize);
    /// The key file changed; it is read on a worker.
    fn set_key_file(&mut self, path: Option<PathBuf>);
    /// The command palette's entries.
    fn palette(&self, form: KeyForm) -> Vec<Entry>;
    /// Runs a palette entry.
    fn run_entry(&mut self, target: Target);
    /// The main window was resized.
    fn resized(&mut self, size: WindowSize);
    /// Starts the watchdog thread.
    fn start_watchdog(
        &mut self,
        probe: Arc<Probe>,
        crumbs: Arc<Breadcrumb>,
        post: Arc<dyn Fn() + Send + Sync>,
    );
    /// Runs the view's `work` on a worker.
    fn start_view_render(&mut self, work: Box<dyn FnOnce(&CancelToken) + Send>);
    /// Stops every worker within `bound`.
    fn close(self, bound: Duration) -> CloseReport;
}

/// The bound of the controller's close.
pub const BOUND: Duration = Duration::from_secs(10);

/// How long opening a URL, the guide or a folder shows the busy cursor.
pub const OPEN_BUSY: Duration = Duration::from_secs(1);

// Timer ids of the main window; `send::drag::SCROLL_TIMER` (3) is the
// Send window's own, and a new id differs from all four.
const OPEN_TIMER: usize = 1;
const WATCHDOG_TIMER: usize = 2;
const ANNOUNCE_TIMER: usize = 10;

/// Control ids of the shared parts; a program's own start at 100.
pub mod ids {
    /// The profile switcher.
    pub const PROFILES: u16 = 10;
    /// The new-warning marker.
    pub const WARNING: u16 = 11;
    /// The status line.
    pub const STATUS: u16 = 12;
    /// The fingerprint.
    pub const FINGERPRINT: u16 = 13;
    /// The connection indicator's dot.
    pub const DOT: u16 = 14;
    /// The connection indicator's word.
    pub const WORD: u16 = 15;
}

/// Fonts and metrics of the window at its DPI and zoom.
pub struct Ui {
    /// The window font.
    pub font: Font,
    /// The bold font.
    pub bold: Font,
    /// Sizes from the font.
    pub m: Metrics,
    /// Zoom in percent.
    pub zoom: u16,
    /// The DPI the fonts and window icons are made for.
    dpi: u32,
    window_icons: (Option<HIcon>, Option<HIcon>),
}

impl Ui {
    /// Fonts and metrics for the window's DPI and `zoom`. The window icons
    /// are `kept`, or rendered and set when `kept` is `None`: they depend
    /// on the DPI only.
    fn new(
        program: Program,
        window: Hwnd,
        zoom: u16,
        kept: Option<(Option<HIcon>, Option<HIcon>)>,
    ) -> Ui {
        let dpi = window.dpi();
        let font = Font::message(dpi, zoom, false);
        let bold = Font::message(dpi, zoom, true);
        parts::mark("fonts");
        let m = Metrics::of(window, &font);
        parts::mark("metrics");
        let window_icons = kept.unwrap_or_else(|| {
            let small = icons::app_icon(program, false, gdi::small_icon(dpi));
            let large = icons::app_icon(program, false, gdi::large_icon(dpi));
            if let (Some(s), Some(l)) = (&small, &large) {
                gdi::set_window_icons(window, s, l);
            }
            parts::mark("window-icons");
            (small, large)
        });
        Ui {
            font,
            bold,
            m,
            zoom,
            dpi,
            window_icons,
        }
    }
}

/// One program window's shared state over its controller `C`.
pub struct Frame<C: FrameController> {
    /// The program.
    pub program: Program,
    /// The controller slot and watchdog runner.
    pub shell: Shell<C>,
    /// The main window.
    pub window: Hwnd,
    /// The keymap commands by menu id.
    pub commands: Commands,
    /// The profile switcher.
    pub profiles: Hwnd,
    /// The fingerprint label.
    pub fingerprint: Hwnd,
    /// The status line.
    pub status: Hwnd,
    /// The connection indicator before the status line.
    pub indicator: Indicator,
    /// The new-warning marker.
    pub warning: Hwnd,
    /// The tooltips.
    pub tips: Tips,
    /// Fonts and metrics.
    pub ui: RefCell<Ui>,
    /// The palette and UI icons, shared with the open dialogs.
    pub current: Current,
    /// The program's command runner, the one every menu item calls.
    pub run: RefCell<Option<Runner>>,
    /// Reapplies the program's button icons after a zoom, theme or DPI
    /// change, before the old icons are released.
    pub on_rebuild: RefCell<Option<Rc<dyn Fn()>>>,
    /// Every control a font or theme change reaches.
    pub controls: RefCell<Vec<Hwnd>>,
    /// The headings among them, which take the bold font.
    pub headings: RefCell<Vec<Hwnd>>,
    /// The hint labels among them, drawn in the hint gray.
    pub hints: RefCell<Vec<Hwnd>>,
    /// The open dialogs.
    pub dialogs: RefCell<Vec<Hwnd>>,
    /// The open update dialog; its `WM_DESTROY` sets it back to
    /// `Hwnd::NONE`.
    pub update_dialog: Cell<Hwnd>,
    /// The open Manage Profiles dialog.
    pub manage: RefCell<Option<Weak<crate::manage::Manage<C>>>>,
    /// The open Show Log window.
    pub log_window: RefCell<Option<Weak<crate::help::LogWindow>>>,
    /// The profile names, in order.
    pub names: RefCell<Vec<String>>,
    accel: RefCell<Option<Accel>>,
    system_dark: Cell<bool>,
    theme: Cell<Theme>,
    states: RefCell<Vec<(CommandId, Enabled, Option<bool>)>>,
    busy: Cell<bool>,
    opening: Cell<bool>,
    seen_warnings: Cell<u64>,
    install_dir: PathBuf,
    dispatcher: RefCell<Option<Arc<WinDispatcher<C::Msg>>>>,
    label: Cell<fn(&C::Msg) -> &'static str>,
    deferred: RefCell<VecDeque<Task>>,
    probe: RefCell<Option<Arc<Probe>>>,
    log_pending: Arc<AtomicBool>,
    rendered: Arc<Mutex<Option<Rendered>>>,
    rendering: Cell<bool>,
    icons_waiting: Cell<bool>,
    /// The icons of the old size, which the menus and buttons hold while a
    /// new size waits for its render.
    kept_icons: RefCell<Option<Rc<Icons>>>,
    last_focus: Cell<Hwnd>,
    handoff: crate::focus::Handoff,
    announcing: crate::announce::Queue,
    quitting: Cell<bool>,
}

/// The program's command runner.
pub type Runner = Rc<dyn Fn(CommandId)>;

/// UI work deferred to a later loop turn, under its label.
type Task = (&'static str, Box<dyn FnOnce()>);

fn no_label<M>(_: &M) -> &'static str {
    "msg"
}

impl<C: FrameController> Frame<C> {
    /// A frame over the main window `window`: the menu bar, the shared
    /// controls, the theme chosen at start and the program icon.
    pub fn new(program: Program, window: Hwnd, theme: Theme, install_dir: PathBuf) -> Rc<Frame<C>> {
        let system_dark = theme::system_dark();
        let dark = theme::is_dark(theme, system_dark);
        theme::menus_follow(dark);
        let ui = Ui::new(program, window, 100, None);
        let current = Current::new(
            Palette::new(dark),
            Icons::new(dark, theme::menus_dark(), window.dpi()),
        );
        let commands = Commands::new(program);
        menus::build_bar(window, &commands, &current.icons());
        let profiles = controls::create(window, Kind::Combo, ids::PROFILES, "");
        let fingerprint = controls::create(window, Kind::ReadOnly, ids::FINGERPRINT, "");
        fingerprint.subclass();
        let indicator = Indicator::new(window, program, (ids::DOT, ids::WORD));
        let status = controls::create(window, Kind::Text, ids::STATUS, "");
        let warning = controls::create(window, Kind::Button, ids::WARNING, catalog::NEW_WARNING);
        warning.show(false);
        let word = indicator.word;
        // The window font, as `Frame::add` gives every later control: a
        // control left on the system font draws its text large and bold.
        for c in [profiles, fingerprint, word, status, warning] {
            controls::set_font(c, &ui.font);
        }
        let tips = Tips::new(window);
        let frame = Rc::new(Frame {
            program,
            shell: Shell::default(),
            window,
            accel: RefCell::new(menus::accelerators(&commands)),
            commands,
            profiles,
            fingerprint,
            status,
            indicator,
            warning,
            tips,
            ui: RefCell::new(ui),
            current,
            run: RefCell::new(None),
            on_rebuild: RefCell::new(None),
            controls: RefCell::new(vec![profiles, fingerprint, word, status, warning]),
            headings: RefCell::new(Vec::new()),
            hints: RefCell::new(Vec::new()),
            dialogs: RefCell::new(Vec::new()),
            update_dialog: Cell::new(Hwnd::NONE),
            manage: RefCell::new(None),
            log_window: RefCell::new(None),
            names: RefCell::new(Vec::new()),
            system_dark: Cell::new(system_dark),
            theme: Cell::new(theme),
            states: RefCell::new(Vec::new()),
            busy: Cell::new(false),
            opening: Cell::new(false),
            seen_warnings: Cell::new(logs::get().map_or(0, logs::Logs::warnings)),
            install_dir,
            dispatcher: RefCell::new(None),
            label: Cell::new(no_label::<C::Msg>),
            deferred: RefCell::new(VecDeque::new()),
            probe: RefCell::new(None),
            log_pending: Arc::new(AtomicBool::new(false)),
            rendered: Arc::default(),
            rendering: Cell::new(false),
            icons_waiting: Cell::new(false),
            kept_icons: RefCell::new(None),
            // The first control in reading order has the focus at start.
            last_focus: Cell::new(profiles),
            handoff: crate::focus::Handoff::default(),
            announcing: crate::announce::Queue::new(status),
            quitting: Cell::new(false),
        });
        let parts = [
            (
                profiles,
                Control::Receive(qconvoy_app::receive::ReceiveControl::ProfileSwitcher),
            ),
            (fingerprint, Control::Part(labels::Part::Fingerprint)),
            (status, Control::Part(labels::Part::Status)),
        ];
        for (c, control) in parts {
            let control = match (program, control) {
                (Program::Send, Control::Receive(_)) => {
                    Control::Send(qconvoy_app::send::SendControl::ProfileSwitcher)
                }
                (_, other) => other,
            };
            frame.tip(c, control, Ok(()));
        }
        frame.tips.set(warning, catalog::NEW_WARNING_HINT);
        frame
    }

    /// Adds a heading label in the bold window font, as GTK's `heading`
    /// style draws it.
    pub fn add_heading(&self, id: u16, text: &str) -> Hwnd {
        let c = self.add(Kind::Label, id, text);
        controls::set_font(c, &self.ui.borrow().bold);
        self.headings.borrow_mut().push(c);
        c
    }

    /// Adds a hint label, drawn in the hint gray.
    pub fn add_hint(&self, id: u16, text: &str) -> Hwnd {
        let c = self.add(Kind::Text, id, text);
        self.hints.borrow_mut().push(c);
        c
    }

    /// Adds a program control in the window font; an edit is subclassed for
    /// its context menu and keys.
    pub fn add(&self, kind: Kind, id: u16, text: &str) -> Hwnd {
        let c = controls::create(self.window, kind, id, text);
        controls::set_font(c, &self.ui.borrow().font);
        if controls::is_edit(c) || kind == Kind::Table {
            c.subclass();
        }
        self.controls.borrow_mut().push(c);
        c
    }

    /// Sets the tooltip of `hwnd` for `control` in the state `enabled`.
    pub fn tip(&self, hwnd: Hwnd, control: Control, enabled: Enabled) {
        let text = labels::tooltip(self.program, control, KeyForm::Windows, enabled);
        self.tips.set(hwnd, &text);
    }

    /// The accelerator table.
    pub fn accel(&self) -> std::cell::Ref<'_, Option<Accel>> {
        self.accel.borrow()
    }

    /// Sets the program's command runner and the dispatcher's labels.
    pub fn set_runner(&self, run: Runner, label: fn(&C::Msg) -> &'static str) {
        *self.run.borrow_mut() = Some(run);
        self.label.set(label);
    }

    /// Runs `id` through the program's runner.
    pub fn run_command(&self, id: CommandId) {
        let run = self.run.borrow().clone();
        if let Some(run) = run {
            run(id);
        }
    }

    /// The dispatcher worker messages reach the controller through.
    pub fn dispatcher(&self) -> Arc<WinDispatcher<C::Msg>> {
        let d = Arc::new(WinDispatcher::new(self.window));
        *self.dispatcher.borrow_mut() = Some(Arc::clone(&d));
        d
    }

    /// The look dialogs take from this window.
    pub fn look(&self) -> Look {
        Look {
            zoom: self.ui.borrow().zoom,
            current: self.current.clone(),
        }
    }

    /// The window a new dialog belongs to: Manage Profiles while open,
    /// else the main window.
    pub fn owner(&self) -> Hwnd {
        self.manage
            .borrow()
            .as_ref()
            .and_then(Weak::upgrade)
            .map_or(self.window, |m| m.hwnd())
    }

    /// Records an open dialog so the quit closes it.
    pub fn opened(&self, dialog: Hwnd) {
        let mut list = self.dialogs.borrow_mut();
        list.retain(|d| d.exists());
        list.push(dialog);
    }

    /// Queues `task` for a later loop turn, under `label`.
    pub fn defer(&self, label: &'static str, task: Box<dyn FnOnce()>) {
        if self.quitting.get() {
            return;
        }
        self.deferred.borrow_mut().push_back((label, task));
        Wake::Deferred.post(self.window);
    }

    fn run_deferred(&self) {
        loop {
            let next = self.deferred.borrow_mut().pop_front();
            let Some((label, task)) = next else { return };
            // A chooser runs its own modal loop; it is not a UI task, and
            // the probe waits for it.
            if label == "chooser" {
                let probe = self.probe.borrow().clone();
                let _modal = probe.as_ref().map(|p| p.modal());
                task();
            } else {
                self.shell.run(label, task);
            }
        }
    }

    /// The busy cursor while the busy count is above zero or an open
    /// started in the last second.
    pub fn busy_cursor(&self) -> bool {
        self.busy.get() || self.opening.get()
    }

    fn render_cursor(&self) {
        if window::window_under_cursor() == self.window {
            window::refresh_cursor();
        }
    }

    /// Shows the busy cursor for [`OPEN_BUSY`].
    pub fn opening(&self) {
        self.opening.set(true);
        let ms = u32::try_from(OPEN_BUSY.as_millis()).unwrap_or(1000);
        self.window.set_timer(OPEN_TIMER, ms);
        self.render_cursor();
    }

    fn fail_open(&self, what: &Path, why: &str) {
        let text = catalog::open_failed(&what.to_string_lossy(), why);
        warn!("{text}");
        self.status.set_text(&text);
    }
}
