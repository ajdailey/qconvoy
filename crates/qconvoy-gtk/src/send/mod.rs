//! `qconvoy-send`: the Send window over `SendController`.
//!
//! [`run`] resolves the settings directory, installs the logger, loads the
//! settings before the first window and runs the GTK application. The window
//! forwards every input to the controller through the [`Shell`] and renders
//! what the controller sends back through [`view::GtkSendView`].

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;

use gtk4::prelude::*;
use gtk4::{gio, glib};
use log::{error, info, warn};
use qconvoy_app::catalog;
use qconvoy_app::fields::SendFields;
use qconvoy_app::keymap::Program;
use qconvoy_app::send::engine::CoreSend;
use qconvoy_app::send::{SendController, SendMsg};
use qconvoy_app::watchdog::Probe;
use qconvoy_app::{Startup, launch, logs};

use crate::help::LogWindow;
use crate::lifecycle::{self, Stop};
use crate::shell::Shell;
use crate::theme::ThemeFollow;
use crate::wake::{GlibDispatcher, Waker};

mod commands;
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

/// One Send window and everything the view needs besides its widgets.
pub struct App {
    /// The controller slot.
    pub shell: Shell<Controller>,
    /// The widgets.
    pub w: Widgets,
    /// Theme and zoom.
    pub theme: Rc<ThemeFollow>,
    /// Help > Show Log.
    pub log_window: Rc<LogWindow>,
    busy: Cell<bool>,
    opening: Cell<u32>,
    seen_warnings: Cell<u64>,
    install_dir: PathBuf,
    dispatcher: RefCell<Option<Arc<GlibDispatcher<SendMsg>>>>,
    log_waker: RefCell<Option<Waker>>,
    quitting: Cell<bool>,
}

impl App {
    /// The busy cursor while the controller's busy count is above zero or
    /// an open started in the last second.
    pub fn render_cursor(&self) {
        let busy = self.busy.get() || self.opening.get() > 0;
        self.w
            .window
            .set_cursor_from_name(busy.then_some("progress"));
    }

    /// Shows the busy cursor for [`crate::open::OPEN_BUSY`].
    pub fn opening(self: &Rc<Self>) {
        self.opening.set(self.opening.get().saturating_add(1));
        self.render_cursor();
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(crate::open::OPEN_BUSY, move || {
            if let Some(app) = weak.upgrade() {
                app.opening.set(app.opening.get().saturating_sub(1));
                app.render_cursor();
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
            if let Some(app) = weak.upgrade() {
                app.w.status.set_text(&text);
            }
        }
    }

    /// Opens a fixed project URL.
    pub fn open_url(self: &Rc<Self>, url: &str) {
        self.opening();
        let window: gtk4::Window = self.w.window.clone().upcast();
        crate::open::uri(&window, url, self.fail_open(Path::new(url)));
    }

    /// Help > User Guide: the shipped `guide.html` beside the binary, or a
    /// notice naming it.
    pub fn open_guide(self: &Rc<Self>) {
        let guide = self.install_dir.join("guide.html");
        let uri = gio::File::for_path(&guide).uri();
        self.opening();
        let weak = Rc::downgrade(self);
        let shown = guide.to_string_lossy().into_owned();
        let window: gtk4::Window = self.w.window.clone().upcast();
        crate::open::uri(&window, &uri, move |_| {
            if let Some(app) = weak.upgrade() {
                app.w.status.set_text(&catalog::guide_missing(&shown));
            }
        });
    }

    /// Shows the new-warning marker when a warning arrived since Show Log
    /// last opened, and refreshes an open Show Log.
    fn log_changed(&self) {
        let warnings = logs::get().map_or(0, logs::Logs::warnings);
        self.w
            .warning
            .set_visible(warnings > self.seen_warnings.get());
        self.log_window.refresh();
    }

    /// Opens Show Log and clears the marker.
    pub fn show_log(self: &Rc<Self>) {
        self.seen_warnings
            .set(logs::get().map_or(0, logs::Logs::warnings));
        self.w.warning.set_visible(false);
        let window: gtk4::Window = self.w.window.clone().upcast();
        self.log_window.show(&window);
    }

    /// The ordered quit: publish the window size, hide the window, close the
    /// controller within the bound, stop every callback. Idempotent.
    pub fn quit(&self) {
        if self.quitting.replace(true) {
            return;
        }
        let size = qconvoy_app::prefs::WindowSize {
            width: u32::try_from(self.w.window.width()).unwrap_or(0),
            height: u32::try_from(self.w.window.height()).unwrap_or(0),
        };
        if size.width > 0 && size.height > 0 {
            self.shell.with("resized", |c| c.resized(size));
        }
        self.w.window.set_visible(false);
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

/// Builds the Send window for `gtk_app` over `startup` and starts its
/// controller and watchdog. The window is not shown yet.
pub fn build(gtk_app: &gtk4::Application, startup: Startup<SendFields>) -> Rc<App> {
    crate::icons::register_app_icons();
    let size = startup.prefs.window;
    let install_dir = startup.settings.install_dir.clone();
    let app = Rc::new_cyclic(|weak: &std::rc::Weak<App>| {
        let run_weak = weak.clone();
        let run: Rc<dyn Fn(qconvoy_app::keymap::CommandId)> = Rc::new(move |id| {
            if let Some(app) = run_weak.upgrade() {
                commands::run(&app, id);
            }
        });
        let icons_weak = weak.clone();
        let theme = ThemeFollow::new(move |dark| {
            if let Some(app) = icons_weak.upgrade() {
                app.w.icons.reink(dark);
            }
        });
        let w = Widgets::build(gtk_app, run, theme.dark());
        App {
            shell: Shell::new(),
            w,
            theme,
            log_window: Rc::new(LogWindow::default()),
            busy: Cell::new(false),
            opening: Cell::new(0),
            seen_warnings: Cell::new(logs::get().map_or(0, logs::Logs::warnings)),
            install_dir,
            dispatcher: RefCell::new(None),
            log_waker: RefCell::new(None),
            quitting: Cell::new(false),
        }
    });
    if let Some(size) = size {
        app.w.window.set_default_size(
            i32::try_from(size.width).unwrap_or(900),
            i32::try_from(size.height).unwrap_or(640),
        );
    }
    crate::menus::Actions::accelerators(Program::Send, gtk_app);
    let weak = Rc::downgrade(&app);
    let dispatcher = GlibDispatcher::new(move |queue| {
        weak.upgrade()
            .is_none_or(|app| app.shell.drain(queue, label, Controller::handle))
    });
    *app.dispatcher.borrow_mut() = Some(Arc::clone(&dispatcher));
    let view = GtkSendView::new(Rc::downgrade(&app));
    let controller = SendController::new(view, startup, dispatcher, Arc::new(CoreSend));
    app.shell.install(controller);
    let weak = Rc::downgrade(&app);
    app.shell.on_panic_storm(move || {
        if let Some(app) = weak.upgrade() {
            glib::idle_add_local_once(move || app.w.window.close());
        }
    });
    signals::connect(&app);
    let weak = Rc::downgrade(&app);
    let waker = Waker::new(move || {
        if let Some(app) = weak.upgrade() {
            app.log_changed();
        }
    });
    if let Some(l) = logs::get() {
        let w = waker.clone();
        l.set_listener(Some(Arc::new(move || w.wake())));
    }
    *app.log_waker.borrow_mut() = Some(waker);
    start_watchdog_after_first_frame(&app);
    app
}

/// Starts the watchdog one main-loop turn after the window's first frame:
/// the first frame realizes the window and loads the theme, a one-time cost
/// the watchdog would report as a stall.
fn start_watchdog_after_first_frame(app: &Rc<App>) {
    let weak = Rc::downgrade(app);
    app.w.window.add_tick_callback(move |_, _| {
        let weak = weak.clone();
        glib::idle_add_local_once(move || {
            if let Some(app) = weak.upgrade() {
                start_watchdog(&app);
            }
        });
        glib::ControlFlow::Break
    });
}

fn start_watchdog(app: &Rc<App>) {
    let probe = Arc::new(Probe::default());
    let ran = Arc::clone(&probe);
    let post: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        let ran = Arc::clone(&ran);
        glib::idle_add_once(move || {
            ran.ran(std::time::Instant::now());
        });
    });
    let crumbs = app.shell.crumbs();
    app.shell
        .with("start-watchdog", |c| c.start_watchdog(probe, crumbs, post));
}

/// Runs `qconvoy-send`; the exit code is 0 after a clean quit.
pub fn run() -> ExitCode {
    let name = logs::program_name(Program::Send);
    let dumps = launch::disable_core_dumps();
    let args = match launch::parse(std::env::args_os().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{name}: {e}\n{}", launch::usage(name));
            return ExitCode::from(2);
        }
    };
    let settings = match launch::settings(&args, &launch::install_dir()) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{name}: {e}");
            return ExitCode::from(2);
        }
    };
    if let Err(e) = logs::install(Program::Send, &settings.log_dir()) {
        eprintln!("{name}: {e}");
    }
    if let Err(e) = dumps {
        warn!("{e}");
    }
    let startup = qconvoy_app::load::<SendFields>(Program::Send, settings);
    if startup.prefs.debug_log_file
        && let Some(Err(e)) = logs::get().map(|l| l.set_debug_file(true))
    {
        warn!("{e}");
    }
    info!("{name} {} starting", env!("CARGO_PKG_VERSION"));
    let gtk_app = gtk4::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    let pending = Rc::new(RefCell::new(Some(startup)));
    let built: Rc<RefCell<Option<Rc<App>>>> = Rc::new(RefCell::new(None));
    let stop = Rc::new(Cell::new(Stop::Running));
    let on_built = Rc::clone(&built);
    let on_stop = Rc::clone(&stop);
    gtk_app.connect_activate(move |gtk_app| {
        if let Some(app) = on_built.borrow().as_ref() {
            app.w.window.present();
            return;
        }
        if let Some(e) = gtk4::check_version(4, 12, 0) {
            error!("GTK 4.12 or later is required: {e}");
            on_stop.set(Stop::Forced);
            gtk_app.quit();
            return;
        }
        let Some(mut startup) = pending.borrow_mut().take() else {
            return;
        };
        startup.runtime = lifecycle::runtime();
        let app = build(gtk_app, startup);
        lifecycle::watch_signals(&app.w.window);
        app.w.window.present();
        *on_built.borrow_mut() = Some(app);
    });
    let on_built = Rc::clone(&built);
    gtk_app.connect_shutdown(move |_| {
        if let Some(app) = on_built.borrow().as_ref() {
            app.quit();
        }
    });
    let status = gtk_app.run_with_args(&[name]);
    let app_stop = built.borrow().as_ref().map(|a| a.shell.stop());
    built.borrow_mut().take();
    let code = lifecycle::exit_code(status, stop.get(), app_stop);
    info!("stopped, exit code {code}");
    log::logger().flush();
    ExitCode::from(code)
}
