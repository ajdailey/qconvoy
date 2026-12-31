//! What both program windows share: the window with its menu bar, profile
//! switcher, fingerprint and status row, [`Frame`], which carries out every
//! `WindowView` call and the commands that act on the window, the ordered
//! quit and the program startup [`run`].
//!
//! Each program's view implements its own view trait and passes every
//! `WindowView` call to its [`Frame`]; the program adds its own controls to
//! the frame's content view and lays them out.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;

use log::warn;
use objc2::Message;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAccessibility, NSButton, NSImageView, NSMenuItem, NSPopUpButton, NSProgressIndicator,
    NSProgressIndicatorStyle, NSTextField, NSWindow, NSWindowTabbingMode,
};
use objc2_foundation::NSString;
use qconvoy_app::catalog::{self, Text};
use qconvoy_app::enablement::Enabled;
use qconvoy_app::keymap::{CommandId, KeyForm, Program};
use qconvoy_app::labels::{self, Control, Part};
use qconvoy_app::palette::{Entry, Target as PaletteTarget};
use qconvoy_app::prefs::{Channel, Theme, WindowSize};
use qconvoy_app::view::{Answer, Ask, AskId, Request};
use qconvoy_app::watchdog::{Breadcrumb, Probe};
use qconvoy_app::{CloseReport, logs, parts};

use crate::indicator::Indicator;
use crate::lifecycle::{self, Stop};
use crate::shell::Shell;
use crate::sys::{self, Flipped, Target, WindowDelegate};
use crate::wake::{MacDispatcher, Waker};
use crate::widgets::{self, Weight};
use crate::{about, dialogs, focus, help, manage, menus, open, settings, theme};

mod commands;
mod startup;
mod window;

pub use commands::{Handler, handler};
pub use startup::{MainWindow, run};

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
    /// The command palette's entries.
    fn palette(&self, form: KeyForm) -> Vec<Entry>;
    /// Runs a palette entry.
    fn run_entry(&mut self, target: PaletteTarget);
    /// Switches to profile `index`.
    fn switch_profile(&mut self, index: usize);
    /// The key file changed; it is read on a worker.
    fn set_key_file(&mut self, path: Option<PathBuf>);
    /// The main window was resized.
    fn resized(&mut self, size: WindowSize);
    /// Starts the watchdog thread.
    fn start_watchdog(
        &mut self,
        probe: Arc<Probe>,
        crumbs: Arc<Breadcrumb>,
        post: Arc<dyn Fn() + Send + Sync>,
    );
    /// Stops every worker within `bound`.
    fn close(self, bound: Duration) -> CloseReport;
}

/// The program's handler of its own control tags.
type OnTag = Rc<dyn Fn(isize)>;

/// The tag of the profile switcher.
const PROFILES: isize = 2;
/// The tag of the new-warning marker.
const WARNING: isize = 3;
/// The first tag a program's own controls take.
pub const PROGRAM_TAGS: isize = 100;

/// One program window's shared state over its controller `C`.
pub struct Frame<C: FrameController> {
    /// The program.
    pub program: Program,
    /// The controller slot and watchdog runner.
    pub shell: Shell<C>,
    /// The main window.
    pub window: Retained<NSWindow>,
    /// The window's content view, y down.
    pub content: Retained<Flipped>,
    /// The status line.
    pub status: Retained<NSTextField>,
    /// The connection indicator.
    pub indicator: Indicator,
    /// The new-warning marker.
    pub warning: Retained<NSButton>,
    /// The busy display: AppKit has no public wait cursor.
    pub spinner: Retained<NSProgressIndicator>,
    /// The profile switcher.
    pub profiles: Retained<NSPopUpButton>,
    /// The key fingerprint.
    pub fingerprint: Retained<NSTextField>,
    /// The menu bar's command items.
    pub items: Vec<(CommandId, Retained<NSMenuItem>)>,
    /// The target of every menu item and control of the window.
    pub target: Retained<Target>,
    /// The program's command runner, the one every menu item calls.
    pub run: Rc<dyn Fn(CommandId)>,
    /// The open Manage Profiles dialog.
    pub manage: RefCell<Option<manage::Manage>>,
    /// The open Settings dialog.
    pub settings: RefCell<Option<settings::Settings>>,
    /// The open Show Log window.
    pub log_window: RefCell<Option<help::LogWindow>>,
    /// The profile names, in order.
    pub names: RefCell<Vec<String>>,
    /// The last update dialog opened.
    pub update_dialog: RefCell<Weak<dialogs::Sheet>>,
    /// The last check state of each check and radio command.
    pub checks: RefCell<HashMap<CommandId, bool>>,
    /// The main window's focus handoff.
    pub handoff: focus::Handoff,
    on_control: RefCell<Option<OnTag>>,
    relayout: RefCell<Option<Rc<dyn Fn()>>>,
    busy: Cell<bool>,
    opening: Cell<u32>,
    seen_warnings: Cell<u64>,
    install_dir: PathBuf,
    dispatcher: RefCell<Option<Arc<MacDispatcher<C::Msg>>>>,
    log_waker: RefCell<Option<Waker>>,
    /// Reports the main run loop's wakes to the watchdog probe.
    wakes: RefCell<Option<sys::WakeObserver>>,
    quitting: Cell<bool>,
    _delegate: Retained<WindowDelegate>,
}

/// The window title of `program`.
pub fn title(program: Program) -> &'static str {
    catalog::text(match program {
        Program::Send => Text::SendTitle,
        Program::Receive => Text::ReceiveTitle,
    })
}

impl<C: FrameController> Frame<C> {
    /// The window of `program` with its menu bar, switcher, fingerprint and
    /// status row; `run` runs a command from its menu item.
    pub fn new(program: Program, install_dir: PathBuf, run: Rc<dyn Fn(CommandId)>) -> Rc<Frame<C>> {
        Rc::new_cyclic(|weak: &Weak<Frame<C>>| {
            let w = weak.clone();
            let target = Target::new(move |tag| {
                if let Some(f) = w.upgrade() {
                    f.on_tag(tag);
                }
            });
            let (bar, items) = menus::menubar(program, &target);
            sys::app().setMainMenu(Some(&bar));
            // No Show Tab Bar or Show All Tabs in View: one window each.
            NSWindow::setAllowsAutomaticWindowTabbing(false, sys::mtm());
            let window = sys::main_window(900.0, 640.0);
            window.setTabbingMode(NSWindowTabbingMode::Disallowed);
            window.setTitle(&NSString::from_str(title(program)));
            window.setAutorecalculatesKeyViewLoop(true);
            let content = Flipped::new();
            window.setContentView(Some(content.view()));
            let w = weak.clone();
            let delegate = WindowDelegate::new(move || {
                if let Some(f) = w.upgrade() {
                    f.close_window();
                }
                true
            });
            sys::set_window_delegate(&window, &delegate);
            let profiles = widgets::popup();
            sys::bind(&profiles, &target, PROFILES);
            let fingerprint = widgets::read_only();
            widgets::describe(&fingerprint, Control::Part(Part::Fingerprint));
            let status = widgets::cut_label("");
            status.setAccessibilityHelp(Some(&NSString::from_str(
                labels::label(Control::Part(Part::Status)).hint,
            )));
            let warning = NSButton::new(sys::mtm());
            warning.setTitle(&NSString::from_str(catalog::NEW_WARNING));
            warning.setBordered(false);
            warning.setHidden(true);
            widgets::tip(&warning, catalog::NEW_WARNING_HINT);
            widgets::zoomed(&warning, Weight::Small);
            sys::bind(&warning, &target, WARNING);
            let spinner = NSProgressIndicator::new(sys::mtm());
            spinner.setStyle(NSProgressIndicatorStyle::Spinning);
            spinner.setIndeterminate(true);
            spinner.setDisplayedWhenStopped(false);
            spinner.setAccessibilityLabel(Some(&NSString::from_str(catalog::BUSY)));
            let indicator = Indicator::new(program);
            for v in [
                profiles.as_ref(),
                fingerprint.as_ref(),
                indicator.dot.as_ref(),
                indicator.word.as_ref(),
                status.as_ref(),
                spinner.as_ref(),
                warning.as_ref(),
            ] {
                content.addSubview(v);
            }
            let w = weak.clone();
            content.on_appearance(move || {
                if let Some(f) = w.upgrade() {
                    f.indicator.redraw(sys::app_is_dark());
                }
            });
            Frame {
                program,
                shell: Shell::new(),
                window,
                content,
                status,
                indicator,
                warning,
                spinner,
                profiles,
                fingerprint,
                items,
                target,
                run,
                manage: RefCell::new(None),
                settings: RefCell::new(None),
                log_window: RefCell::new(None),
                names: RefCell::new(Vec::new()),
                update_dialog: RefCell::new(Weak::new()),
                checks: RefCell::new(HashMap::new()),
                handoff: focus::Handoff::default(),
                on_control: RefCell::new(None),
                relayout: RefCell::new(None),
                busy: Cell::new(false),
                opening: Cell::new(0),
                seen_warnings: Cell::new(logs::get().map_or(0, logs::Logs::warnings)),
                install_dir,
                dispatcher: RefCell::new(None),
                log_waker: RefCell::new(None),
                wakes: RefCell::new(None),
                quitting: Cell::new(false),
                _delegate: delegate,
            }
        })
    }

    /// Sends the program's own control tags (from [`PROGRAM_TAGS`]) to `f`.
    pub fn on_control(&self, f: impl Fn(isize) + 'static) {
        *self.on_control.borrow_mut() = Some(Rc::new(f));
    }

    /// Lays out the program's controls with `f` at each size change and
    /// zoom.
    pub fn on_layout(self: &Rc<Self>, f: impl Fn() + 'static) {
        let f: Rc<dyn Fn()> = Rc::new(f);
        *self.relayout.borrow_mut() = Some(Rc::clone(&f));
        self.content.on_layout(move || f());
    }

    /// Lays the window out again, growing it to its least size when it is
    /// smaller (after a zoom).
    pub fn layout(&self) {
        let f = self.relayout.borrow().clone();
        if let Some(f) = f {
            f();
        }
        parts::mark("relayout");
        self.grow_to_least();
        parts::mark("grow");
    }

    fn on_tag(self: &Rc<Self>, tag: isize) {
        if let Some(id) = menus::command_of(self.program, tag) {
            (self.run)(id);
            return;
        }
        match tag {
            menus::SETTINGS => settings::open(self),
            PROFILES => {
                let i = self.profiles.indexOfSelectedItem();
                if let Ok(i) = usize::try_from(i)
                    && !self.names.borrow().is_empty()
                {
                    self.shell.with("switch-profile", |c| c.switch_profile(i));
                }
            }
            WARNING => self.show_log(),
            _ => {
                let f = self.on_control.borrow().clone();
                if let Some(f) = f {
                    f(tag);
                }
            }
        }
    }

    /// Lays out the status row at `y` across `x` to `x + w`; returns its
    /// height.
    pub fn layout_status(&self, x: f64, y: f64, w: f64) -> f64 {
        let u = widgets::unit();
        let h = widgets::fit(&self.status).height.max(widgets::scaled(16.0));
        let dot = widgets::scaled(16.0);
        widgets::place(&self.indicator.dot, x, y + (h - dot) / 2.0, dot, dot);
        let word = self.indicator.word_width();
        widgets::place(&self.indicator.word, x + dot + u, y, word, h);
        let mut right = x + w;
        if !self.warning.isHidden() {
            let ww = widgets::fit(&self.warning).width;
            right -= ww;
            widgets::place(&self.warning, right, y, ww, h);
            right -= u;
        }
        right -= dot;
        widgets::place(&self.spinner, right, y + (h - dot) / 2.0, dot, dot);
        right -= u;
        let msg = x + dot + u + word + 2.0 * u;
        widgets::place(&self.status, msg, y, right - msg, h);
        h
    }

    /// The window a new dialog belongs to: Manage Profiles while open,
    /// else the main window.
    pub fn owner(&self) -> Retained<NSWindow> {
        match self.manage.borrow().as_ref() {
            Some(m) => m.sheet.panel.window().retain(),
            None => self.window.clone(),
        }
    }

    /// The busy display while the controller's busy count is above zero or
    /// an open started in the last second.
    fn render_busy(&self) {
        sys::spin(&self.spinner, self.busy.get() || self.opening.get() > 0);
    }

    /// Shows the busy display for [`open::OPEN_BUSY`].
    pub fn opening(self: &Rc<Self>) {
        self.opening.set(self.opening.get().saturating_add(1));
        self.render_busy();
        let weak = Rc::downgrade(self);
        crate::wake::after(open::OPEN_BUSY, move || {
            if let Some(f) = weak.upgrade() {
                f.opening.set(f.opening.get().saturating_sub(1));
                f.render_busy();
            }
        });
    }

    /// Shows a failure to open `what` on the status line.
    fn fail_open(&self, what: &Path, why: &str) {
        let text = catalog::open_failed(&what.to_string_lossy(), why);
        warn!("{text}");
        widgets::set_text(&self.status, &text);
    }

    fn opened(self: &Rc<Self>, what: &Path, result: Result<(), String>) {
        self.opening();
        if let Err(why) = result {
            self.fail_open(what, &why);
        }
    }

    /// Opens a fixed project URL.
    pub fn open_url(self: &Rc<Self>, url: &str) {
        let label = "open-url";
        let mut result = Ok(());
        self.shell.run(label, || result = open::url(url));
        self.opened(Path::new(url), result);
    }

    /// Help > User Guide: the shipped `guide.html`, or a status line naming
    /// it.
    pub fn open_guide(self: &Rc<Self>) {
        let guide = guide_path(&self.install_dir);
        let mut result = Ok(());
        self.shell.run("open-guide", || {
            result = objc2_foundation::NSURL::from_file_path(&guide)
                .and_then(|u| u.absoluteString())
                .map_or(Err(String::new()), |u| open::url(&u.to_string()));
        });
        self.opening();
        if result.is_err() {
            widgets::set_text(
                &self.status,
                &catalog::guide_missing(&guide.to_string_lossy()),
            );
        }
    }

    /// Shows the new-warning marker when a warning arrived since Show Log
    /// last opened, and refreshes an open Show Log.
    fn log_changed(&self) {
        let warnings = logs::get().map_or(0, logs::Logs::warnings);
        let show = warnings > self.seen_warnings.get();
        if self.warning.isHidden() == show {
            self.warning.setHidden(!show);
            self.layout();
        }
        if let Some(w) = self.log_window.borrow().as_ref() {
            w.refresh();
        }
    }

    /// Opens Show Log and clears the marker.
    pub fn show_log(self: &Rc<Self>) {
        self.seen_warnings
            .set(logs::get().map_or(0, logs::Logs::warnings));
        if !self.warning.isHidden() {
            self.warning.setHidden(true);
            self.layout();
        }
        help::show_log(self);
    }

    /// True while the busy display shows.
    pub fn busy_shown(&self) -> bool {
        self.busy.get() || self.opening.get() > 0
    }

    /// `WindowView::set_busy`.
    pub fn set_busy(&self, busy: bool) {
        self.busy.set(busy);
        self.render_busy();
    }

    /// `WindowView::set_status`.
    pub fn set_status(&self, text: &str) {
        widgets::set_text(&self.status, text);
    }

    /// `WindowView::set_theme`.
    pub fn set_theme(&self, theme: Theme) {
        theme::apply(theme);
        self.indicator.redraw(sys::app_is_dark());
    }

    /// `WindowView::set_zoom`: every zoomed control's font and icon. The
    /// view sets its own controls' fonts, then calls [`Self::layout`] once.
    pub fn set_zoom(&self, percent: u16) {
        widgets::set_zoom(percent);
    }

    /// `WindowView::set_profiles`. With no profile the one placeholder row
    /// shows; choosing it switches nothing.
    pub fn set_profiles(self: &Rc<Self>, names: &[String], selected: Option<usize>) {
        let p = &self.profiles;
        p.removeAllItems();
        if names.is_empty() {
            p.addItemWithTitle(&NSString::from_str(catalog::NO_PROFILE));
            p.selectItemAtIndex(0);
        } else {
            for n in names {
                p.addItemWithTitle(&NSString::from_str(n));
            }
            let at = selected.and_then(|i| isize::try_from(i).ok()).unwrap_or(-1);
            p.selectItemAtIndex(at);
        }
        *self.names.borrow_mut() = names.to_vec();
        manage::names_changed(self);
    }

    /// `WindowView::set_fingerprint`.
    pub fn set_fingerprint(&self, text: Option<&str>) {
        widgets::set_text(&self.fingerprint, text.unwrap_or(""));
    }

    /// `WindowView::set_connection`.
    pub fn set_connection(&self, state: qconvoy_app::connection::Connection, announce: bool) {
        self.indicator.set(state, announce);
    }

    /// `WindowView::set_commands`.
    pub fn set_commands(self: &Rc<Self>, states: &[(CommandId, Enabled, Option<bool>)]) {
        menus::render(&self.items, states);
        {
            let mut checks = self.checks.borrow_mut();
            for (id, _, check) in states {
                if let Some(on) = check {
                    checks.insert(*id, *on);
                }
            }
        }
        settings::refresh(self);
        manage::schedule_refresh(self);
    }

    /// `WindowView::ask`: the dialog opens over [`Self::owner`] from a later
    /// run-loop turn; its answer reaches the controller from a later turn
    /// too.
    pub fn ask(self: &Rc<Self>, id: AskId, ask: Ask) {
        let weak = Rc::downgrade(self);
        crate::wake::later(move || {
            let Some(f) = weak.upgrade() else { return };
            let owner = f.owner();
            let w = Rc::downgrade(&f);
            let respond: dialogs::Respond = Rc::new(move |id, answer| {
                let w = w.clone();
                crate::wake::later(move || {
                    if let Some(f) = w.upgrade() {
                        f.shell.with("answer", |c| c.answer(id, answer));
                    }
                });
            });
            if let Ask::Update(update) = ask {
                let w = Rc::downgrade(&f);
                let options = Rc::new(move |at_startup, channel| {
                    if let Some(f) = w.upgrade() {
                        f.shell.with("update-options", |c| {
                            c.set_update_options(at_startup, channel);
                        });
                    }
                });
                let sheet = about::update(&owner, &update, options, dialogs::once(respond, id));
                *f.update_dialog.borrow_mut() = Rc::downgrade(&sheet);
            } else {
                dialogs::ask(&owner, id, ask, respond);
            }
        });
    }

    /// `WindowView::request`, carried out without waiting; a request that
    /// opens a dialog or closes the window runs from a later turn.
    pub fn request(self: &Rc<Self>, request: Request) {
        match request {
            Request::CopyText(text) => sys::copy_text(&text),
            Request::ShowInFolder(path) => {
                let mut result = Ok(());
                self.shell
                    .run("show-in-folder", || result = open::containing_folder(&path));
                self.opened(&path, result);
            }
            Request::OpenFolder(path) => {
                let mut result = Ok(());
                self.shell
                    .run("open-folder", || result = open::folder(&path));
                self.opened(&path, result);
            }
            Request::OpenUrl(url) => self.open_url(&url),
            Request::About(model) => {
                let weak = Rc::downgrade(self);
                crate::wake::later(move || {
                    if let Some(f) = weak.upgrade() {
                        about::about(&f, &model);
                    }
                });
            }
            Request::ManageProfiles => {
                let weak = Rc::downgrade(self);
                crate::wake::later(move || {
                    if let Some(f) = weak.upgrade() {
                        manage::open(&f);
                    }
                });
            }
            Request::ShowKeyText(key) => {
                let weak = Rc::downgrade(self);
                crate::wake::later(move || {
                    if let Some(f) = weak.upgrade() {
                        dialogs::show_key(&f.owner(), key);
                    }
                });
            }
            Request::Announce(text) => {
                widgets::set_text(&self.status, &text);
                sys::announce(&self.status, &text);
            }
            Request::CloseUpdate => {
                // Its answer must not re-enter this controller call.
                let sheet = self.update_dialog.borrow().clone();
                crate::wake::later(move || {
                    if let Some(s) = sheet.upgrade() {
                        s.close();
                    }
                });
            }
            Request::CloseWindow => {
                // The ordered quit takes the controller; it must not run
                // inside this controller call.
                let weak = Rc::downgrade(self);
                crate::wake::later(move || {
                    if let Some(f) = weak.upgrade() {
                        f.close_window();
                    }
                });
            }
        }
    }

    /// The ordered quit, then the window closes and the run loop ends.
    pub fn close_window(&self) {
        self.quit();
        self.window.orderOut(None);
        sys::stop_app();
    }

    /// The ordered quit: publish the window size, close the dialogs, hide
    /// the window, close the controller within the bound, stop every
    /// callback. Idempotent.
    pub fn quit(&self) {
        if self.quitting.replace(true) {
            return;
        }
        let size = self.content.frame().size;
        let size = WindowSize {
            width: size.width.max(0.0) as u32,
            height: size.height.max(0.0) as u32,
        };
        if size.width > 0 && size.height > 0 {
            self.shell.with("resized", |c| c.resized(size));
        }
        for sheet in self.window.sheets().iter() {
            self.window.endSheet(&sheet);
        }
        self.manage.borrow_mut().take();
        self.settings.borrow_mut().take();
        self.log_window.borrow_mut().take();
        self.window.orderOut(None);
        widgets::forget(&self.window);
        if let Some(l) = logs::get() {
            l.set_listener(None);
        }
        if let Some(waker) = self.log_waker.borrow_mut().take() {
            waker.dispose();
        }
        self.wakes.borrow_mut().take();
        let stop = match self.shell.take() {
            Some(c) => lifecycle::close(c.close(lifecycle::BOUND)),
            None => Stop::Clean,
        };
        self.shell.set_stop(stop);
        if let Some(d) = self.dispatcher.borrow_mut().take() {
            d.dispose();
        }
        log::logger().flush();
    }

    /// True once the ordered quit ran.
    pub fn quitting(&self) -> bool {
        self.quitting.get()
    }

    /// The program icon as the Dock icon of a program started outside an
    /// application bundle. A bundle's icon stays: macOS draws it with the
    /// margin of the other Dock icons, which an icon set here does not get.
    pub fn set_app_icon(&self) {
        if sys::bundle_has_icon() {
            return;
        }
        if let Some(img) = crate::icons::app(self.program, true, 256.0) {
            sys::set_app_icon(&img);
        }
    }

    /// An image view of the program icon at 48 points for the appearance.
    pub fn app_image(&self) -> Retained<NSImageView> {
        let v = NSImageView::new(sys::mtm());
        v.setImage(
            crate::icons::app(
                self.program,
                sys::app_is_dark(),
                crate::widgets::scaled(48.0),
            )
            .as_deref(),
        );
        v.setAccessibilityElement(false);
        v
    }
}

/// `guide.html` in the bundle's `Contents/Resources`, `install_dir` being
/// `Contents/MacOS`: a file in `Contents/MacOS` is signed as code, so the
/// guide is sealed as a resource there.
pub fn guide_path(install_dir: &Path) -> PathBuf {
    install_dir
        .parent()
        .unwrap_or(install_dir)
        .join("Resources")
        .join("guide.html")
}
