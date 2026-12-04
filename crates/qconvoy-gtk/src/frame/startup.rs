//! The frame's startup: the dispatcher, the controller's install, the
//! watchdog after the first frame, and the program's [`run`].

use std::cell::{Cell, RefCell};
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;

use gtk4::prelude::*;
use gtk4::{gio, glib};
use log::{error, info, warn};
use qconvoy_app::fields::Fields;
use qconvoy_app::keymap::Program;
use qconvoy_app::watchdog::Probe;
use qconvoy_app::{Startup, launch, logs};

use super::{Frame, FrameController};
use crate::lifecycle::{self, Stop};
use crate::wake::{GlibDispatcher, Waker};

impl<C: FrameController> Frame<C> {
    /// The dispatcher worker messages reach the controller through; each
    /// runs under `label(&msg)`.
    pub fn dispatcher(
        self: &Rc<Self>,
        label: fn(&C::Msg) -> &'static str,
    ) -> Arc<GlibDispatcher<C::Msg>> {
        let weak = Rc::downgrade(self);
        let dispatcher = GlibDispatcher::new(move |queue| {
            weak.upgrade()
                .is_none_or(|f| f.shell.drain(queue, label, C::handle))
        });
        *self.dispatcher.borrow_mut() = Some(Arc::clone(&dispatcher));
        dispatcher
    }

    /// Puts the controller in and starts the panic-storm quit, the log
    /// listener and, after the first frame, the watchdog.
    pub fn install(self: &Rc<Self>, controller: C) {
        self.shell.install(controller);
        let weak = Rc::downgrade(self);
        self.shell.on_panic_storm(move || {
            if let Some(f) = weak.upgrade() {
                glib::idle_add_local_once(move || f.window.close());
            }
        });
        let weak = Rc::downgrade(self);
        let waker = Waker::new(move || {
            if let Some(f) = weak.upgrade() {
                f.log_changed();
            }
        });
        if let Some(l) = logs::get() {
            let w = waker.clone();
            l.set_listener(Some(Arc::new(move || w.wake())));
        }
        *self.log_waker.borrow_mut() = Some(waker);
        self.start_watchdog_after_first_frame();
        let weak = Rc::downgrade(self);
        self.window.connect_close_request(move |_| {
            if let Some(f) = weak.upgrade() {
                f.quit();
            }
            glib::Propagation::Proceed
        });
    }

    /// Starts the watchdog one main-loop turn after the window's first
    /// frame: the first frame realizes the window and loads the theme, a
    /// one-time cost the watchdog would report as a stall.
    fn start_watchdog_after_first_frame(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.window.add_tick_callback(move |_, _| {
            let weak = weak.clone();
            glib::idle_add_local_once(move || {
                if let Some(f) = weak.upgrade() {
                    f.start_watchdog();
                }
            });
            glib::ControlFlow::Break
        });
    }

    fn start_watchdog(&self) {
        let probe = Arc::new(Probe::default());
        let ran = Arc::clone(&probe);
        let post: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let ran = Arc::clone(&ran);
            glib::idle_add_once(move || {
                ran.ran(std::time::Instant::now());
            });
        });
        let crumbs = self.shell.crumbs();
        self.shell
            .with("start-watchdog", |c| c.start_watchdog(probe, crumbs, post));
    }
}

/// A program window [`run`] starts.
pub trait MainWindow: 'static {
    /// The main window.
    fn window(&self) -> &gtk4::ApplicationWindow;
    /// The ordered quit.
    fn quit(&self);
    /// How the program stopped.
    fn stop(&self) -> Stop;
}

/// Runs the GTK program `program` with application id `app_id`; `build`
/// builds its window over the loaded settings. The exit code is 0 after a
/// clean quit, 2 for a bad command line.
pub fn run<F: Fields, W: MainWindow>(
    program: Program,
    app_id: &str,
    build: fn(&gtk4::Application, Startup<F>) -> Rc<W>,
) -> ExitCode {
    let name = logs::program_name(program);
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
    // Before any thread: the environment write is refused once one runs.
    let confined = launch::confine_caches(&settings);
    if let Err(e) = logs::install(program, &settings.log_dir()) {
        eprintln!("{name}: {e}");
    }
    if let Err(e) = dumps {
        warn!("{e}");
    }
    confined.iter().for_each(|e| warn!("{e}"));
    let startup = qconvoy_app::load::<F>(program, settings);
    if startup.prefs.debug_log_file
        && let Some(Err(e)) = logs::get().map(|l| l.set_debug_file(true))
    {
        warn!("{e}");
    }
    info!("{name} {} starting", qconvoy_app::about::build_version());
    let gtk_app = gtk4::Application::builder()
        .application_id(app_id)
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    let pending = Rc::new(RefCell::new(Some(startup)));
    let built: Rc<RefCell<Option<Rc<W>>>> = Rc::new(RefCell::new(None));
    let stop = Rc::new(Cell::new(Stop::Running));
    let on_built = Rc::clone(&built);
    let on_stop = Rc::clone(&stop);
    gtk_app.connect_activate(move |gtk_app| {
        if let Some(app) = on_built.borrow().as_ref() {
            app.window().present();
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
        lifecycle::watch_signals(app.window());
        app.window().present();
        *on_built.borrow_mut() = Some(app);
    });
    let on_built = Rc::clone(&built);
    gtk_app.connect_shutdown(move |_| {
        if let Some(app) = on_built.borrow().as_ref() {
            app.quit();
        }
    });
    let status = gtk_app.run_with_args(&[name]);
    let app_stop = built.borrow().as_ref().map(|a| a.stop());
    built.borrow_mut().take();
    let code = lifecycle::exit_code(status, stop.get(), app_stop);
    info!("stopped, exit code {code}");
    log::logger().flush();
    ExitCode::from(code)
}
