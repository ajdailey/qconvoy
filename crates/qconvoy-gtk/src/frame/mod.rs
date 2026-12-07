//! What both program windows share: the window chrome (menu bar, profile
//! switcher, fingerprint, status bar), [`Frame`], which carries out every
//! `WindowView` call and the commands that act on the window, the ordered
//! quit and the program startup [`run`].
//!
//! Each program's view implements its own view trait and passes every
//! `WindowView` call to its [`Frame`]; its window builds the program's own
//! widgets around a [`Chrome`].

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gtk4::prelude::*;
use gtk4::{gio, glib};
use log::warn;
use qconvoy_app::catalog;
use qconvoy_app::enablement::Enabled;
use qconvoy_app::keymap::{CommandId, KeyForm, Program};
use qconvoy_app::palette::{Entry, Target};
use qconvoy_app::prefs::{Channel, Theme, WindowSize};
use qconvoy_app::view::{Answer, Ask, AskId, Request};
use qconvoy_app::watchdog::{Breadcrumb, Probe};
use qconvoy_app::{CloseReport, logs};

use crate::help::LogWindow;
use crate::icons::Icons;
use crate::indicator::Indicator;
use crate::lifecycle::{self, Stop};
use crate::menus::Actions;
use crate::shell::Shell;
use crate::theme::ThemeFollow;
use crate::wake::{GlibDispatcher, Waker};
use crate::{about, dialogs, manage, open};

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
    /// Stops every worker within `bound`.
    fn close(self, bound: Duration) -> CloseReport;
}

/// The window icon name of `program`.
pub fn icon_name(program: Program) -> &'static str {
    match program {
        Program::Send => "qconvoy",
        Program::Receive => "qconvoy-receive",
    }
}

mod chrome;
mod commands;
mod startup;

pub use chrome::Chrome;
pub use commands::{Handler, handler};
pub use startup::{MainWindow, run};

/// One program window's shared state over its controller `C`.
pub struct Frame<C: FrameController> {
    /// The program.
    pub program: Program,
    /// The controller slot and watchdog runner.
    pub shell: Shell<C>,
    /// The main window.
    pub window: gtk4::ApplicationWindow,
    /// The status line.
    pub status: gtk4::Label,
    /// The connection indicator.
    pub indicator: Rc<Indicator>,
    /// The new-warning marker.
    pub warning: gtk4::Button,
    /// The profile switcher.
    pub profiles: gtk4::DropDown,
    /// The switcher's names.
    pub profile_names: gtk4::StringList,
    /// The key fingerprint.
    pub fingerprint: gtk4::Entry,
    /// The window actions.
    pub actions: Actions,
    /// The inked UI icons.
    pub icons: Rc<Icons>,
    /// Theme and zoom.
    pub theme: Rc<ThemeFollow>,
    /// Help > Show Log.
    pub log_window: Rc<LogWindow>,
    /// The program's command runner, the one every action calls.
    pub run: Rc<dyn Fn(CommandId)>,
    /// The open Manage Profiles dialog.
    pub manage: RefCell<Option<manage::Manage>>,
    /// The profile names, in order.
    pub names: RefCell<Vec<String>>,
    /// The last update dialog opened.
    pub update_dialog: RefCell<glib::WeakRef<gtk4::Window>>,
    busy: Cell<bool>,
    opening: Cell<u32>,
    seen_warnings: Cell<u64>,
    install_dir: PathBuf,
    dispatcher: RefCell<Option<Arc<GlibDispatcher<C::Msg>>>>,
    log_waker: RefCell<Option<Waker>>,
    quitting: Cell<bool>,
    /// The main window's focus handoff.
    pub handoff: crate::focus::Handoff,
}

impl<C: FrameController> Frame<C> {
    /// A frame over `chrome`; its theme inks `chrome`'s icons now and on
    /// every switch.
    pub fn new(
        program: Program,
        chrome: &Chrome,
        install_dir: PathBuf,
        run: Rc<dyn Fn(CommandId)>,
    ) -> Rc<Frame<C>> {
        let icons = Rc::clone(&chrome.icons);
        let indicator = Rc::clone(&chrome.indicator);
        let theme = ThemeFollow::new(move |dark| {
            icons.reink(dark);
            indicator.redraw(dark);
        });
        chrome.icons.reink(theme.dark());
        chrome.indicator.redraw(theme.dark());
        Rc::new(Frame {
            program,
            shell: Shell::new(),
            window: chrome.window.clone(),
            status: chrome.status.clone(),
            indicator: Rc::clone(&chrome.indicator),
            warning: chrome.warning.clone(),
            profiles: chrome.profiles.clone(),
            profile_names: chrome.profile_names.clone(),
            fingerprint: chrome.fingerprint.clone(),
            actions: chrome.actions.clone(),
            icons: Rc::clone(&chrome.icons),
            theme,
            log_window: Rc::new(LogWindow::default()),
            run,
            manage: RefCell::new(None),
            names: RefCell::new(Vec::new()),
            update_dialog: RefCell::new(glib::WeakRef::new()),
            busy: Cell::new(false),
            opening: Cell::new(0),
            seen_warnings: Cell::new(logs::get().map_or(0, logs::Logs::warnings)),
            install_dir,
            dispatcher: RefCell::new(None),
            log_waker: RefCell::new(None),
            quitting: Cell::new(false),
            handoff: crate::focus::Handoff::default(),
        })
    }

    /// The window a new dialog belongs to: Manage Profiles while open,
    /// else the main window.
    pub fn owner(&self) -> gtk4::Window {
        match self.manage.borrow().as_ref() {
            Some(m) => m.window.clone(),
            None => self.window.clone().upcast(),
        }
    }

    /// The busy cursor while the controller's busy count is above zero or
    /// an open started in the last second.
    pub fn render_cursor(&self) {
        let busy = self.busy.get() || self.opening.get() > 0;
        self.window.set_cursor_from_name(busy.then_some("progress"));
    }

    /// Shows the busy cursor for [`open::OPEN_BUSY`].
    pub fn opening(self: &Rc<Self>) {
        self.opening.set(self.opening.get().saturating_add(1));
        self.render_cursor();
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(open::OPEN_BUSY, move || {
            if let Some(f) = weak.upgrade() {
                f.opening.set(f.opening.get().saturating_sub(1));
                f.render_cursor();
            }
        });
    }

    /// A failure report for opening `what`, shown on the status line.
    pub fn fail_open(self: &Rc<Self>, what: &Path) -> impl Fn(String) + 'static {
        let weak = Rc::downgrade(self);
        let what = what.to_string_lossy().into_owned();
        move |why| {
            let text = catalog::open_failed(&what, &why);
            warn!("{text}");
            if let Some(f) = weak.upgrade() {
                f.status.set_text(&text);
            }
        }
    }

    /// Opens a fixed project URL.
    pub fn open_url(self: &Rc<Self>, url: &str) {
        self.opening();
        let window: gtk4::Window = self.window.clone().upcast();
        open::uri(&window, url, self.fail_open(Path::new(url)));
    }

    /// Help > User Guide: the shipped `guide.html` beside the binary, or a
    /// status line naming it.
    pub fn open_guide(self: &Rc<Self>) {
        let guide = self.install_dir.join("guide.html");
        let uri = gio::File::for_path(&guide).uri();
        self.opening();
        let weak = Rc::downgrade(self);
        let shown = guide.to_string_lossy().into_owned();
        let window: gtk4::Window = self.window.clone().upcast();
        open::uri(&window, &uri, move |_| {
            if let Some(f) = weak.upgrade() {
                f.status.set_text(&catalog::guide_missing(&shown));
            }
        });
    }

    /// Shows the new-warning marker when a warning arrived since Show Log
    /// last opened, and refreshes an open Show Log.
    fn log_changed(&self) {
        let warnings = logs::get().map_or(0, logs::Logs::warnings);
        self.warning
            .set_visible(warnings > self.seen_warnings.get());
        self.log_window.refresh();
    }

    /// Opens Show Log and clears the marker.
    pub fn show_log(self: &Rc<Self>) {
        self.seen_warnings
            .set(logs::get().map_or(0, logs::Logs::warnings));
        self.warning.set_visible(false);
        let window: gtk4::Window = self.window.clone().upcast();
        self.log_window.show(&window);
    }

    /// `WindowView::set_busy`.
    pub fn set_busy(&self, busy: bool) {
        self.busy.set(busy);
        self.render_cursor();
    }

    /// `WindowView::set_theme`.
    pub fn set_theme(&self, theme: Theme) {
        self.theme.apply(theme);
    }

    /// `WindowView::set_profiles`. With no profile the one placeholder row
    /// shows; selecting it switches nothing.
    pub fn set_profiles(self: &Rc<Self>, names: &[String], selected: Option<usize>) {
        let list = &self.profile_names;
        let shown: Vec<&str> = if names.is_empty() {
            vec![catalog::NO_PROFILE]
        } else {
            names.iter().map(String::as_str).collect()
        };
        list.splice(0, list.n_items(), &shown);
        let at = match selected.and_then(|i| u32::try_from(i).ok()) {
            Some(i) => i,
            None if names.is_empty() => 0,
            None => gtk4::INVALID_LIST_POSITION,
        };
        self.profiles.set_selected(at);
        *self.names.borrow_mut() = names.to_vec();
        manage::names_changed(self);
    }

    /// `WindowView::set_fingerprint`.
    pub fn set_fingerprint(&self, text: Option<&str>) {
        self.fingerprint.set_text(text.unwrap_or(""));
    }

    /// `WindowView::set_commands`.
    pub fn set_commands(self: &Rc<Self>, states: &[(CommandId, Enabled, Option<bool>)]) {
        self.actions.render(states);
        manage::schedule_refresh(self);
    }

    /// `WindowView::ask`: the dialog opens over [`Self::owner`]; its answer
    /// reaches the controller from a later main-loop turn.
    pub fn ask(self: &Rc<Self>, id: AskId, ask: Ask) {
        let owner = self.owner();
        let weak = Rc::downgrade(self);
        let respond: dialogs::Respond = Rc::new(move |id, answer| {
            if let Some(f) = weak.upgrade() {
                // A dialog closed from a controller call must not re-enter it.
                glib::idle_add_local_once(move || {
                    f.shell.with("answer", |c| c.answer(id, answer));
                });
            }
        });
        if let Ask::Update(update) = ask {
            let weak = Rc::downgrade(self);
            let options = Rc::new(move |at_startup, channel| {
                if let Some(f) = weak.upgrade() {
                    f.shell.with("update-options", |c| {
                        c.set_update_options(at_startup, channel)
                    });
                }
            });
            let dialog = about::update(&owner, &update, options, dialogs::once(respond, id));
            *self.update_dialog.borrow_mut() = dialog.downgrade();
        } else {
            dialogs::ask(&owner, id, ask, respond);
        }
    }

    /// `WindowView::request`, carried out without waiting.
    pub fn request(self: &Rc<Self>, request: Request) {
        let window: gtk4::Window = self.window.clone().upcast();
        match request {
            Request::CopyText(text) => window.clipboard().set_text(&text),
            Request::ShowInFolder(path) => {
                self.opening();
                open::containing_folder(&window, &path, self.fail_open(&path));
            }
            Request::OpenFolder(path) => {
                self.opening();
                open::folder(&window, &path, self.fail_open(&path));
            }
            Request::OpenUrl(url) => self.open_url(&url),
            Request::About(model) => {
                let weak = Rc::downgrade(self);
                let open_url = Rc::new(move |url: String| {
                    if let Some(f) = weak.upgrade() {
                        f.open_url(&url);
                    }
                });
                let icon = icon_name(self.program);
                about::about(&window, &model, icon, self.theme.dark(), open_url);
            }
            Request::ManageProfiles => manage::open(self),
            Request::ShowKeyText(key) => dialogs::show_key(&self.owner(), key),
            Request::Announce(text) => self.status.set_text(&text),
            Request::CloseUpdate => {
                // Its answer must not re-enter this controller call.
                if let Some(dialog) = self.update_dialog.borrow().upgrade() {
                    glib::idle_add_local_once(move || dialog.close());
                }
            }
            Request::CloseWindow => {
                // The close runs the ordered quit, which takes the controller;
                // it must not run inside this controller call.
                let window = self.window.clone();
                glib::idle_add_local_once(move || window.close());
            }
        }
    }

    /// The ordered quit: publish the window size, hide the window, close the
    /// controller within the bound, stop every callback. Idempotent.
    pub fn quit(&self) {
        if self.quitting.replace(true) {
            return;
        }
        let size = WindowSize {
            width: u32::try_from(self.window.width()).unwrap_or(0),
            height: u32::try_from(self.window.height()).unwrap_or(0),
        };
        if size.width > 0 && size.height > 0 {
            self.shell.with("resized", |c| c.resized(size));
        }
        if let Some(m) = self.manage.borrow_mut().take() {
            m.window.destroy();
        }
        self.window.set_visible(false);
        self.log_window.close();
        if let Some(l) = logs::get() {
            l.set_listener(None);
        }
        if let Some(waker) = self.log_waker.borrow_mut().take() {
            waker.dispose();
        }
        let stop = match self.shell.take() {
            Some(c) => lifecycle::close(c.close(lifecycle::BOUND)),
            None => Stop::Clean,
        };
        self.shell.set_stop(stop);
        if let Some(d) = self.dispatcher.borrow_mut().take() {
            d.dispose();
        }
        self.theme.stop();
    }

    /// True once the ordered quit ran.
    pub fn quitting(&self) -> bool {
        self.quitting.get()
    }
}
