//! The frame's startup: the dispatcher, the controller's install, the
//! watchdog after the first display, and the program's [`run`].

use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use dispatch2::DispatchQueue;
use log::{info, warn};
use objc2_app_kit::NSApplicationActivationPolicy;
use qconvoy_app::fields::Fields;
use qconvoy_app::keymap::Program;
use qconvoy_app::watchdog::Probe;
use qconvoy_app::{Startup, launch, logs};

use super::{Frame, FrameController};
use crate::lifecycle::{self, Stop};
use crate::sys::{self, AppDelegate};
use crate::wake::{self, MacDispatcher, Waker};

impl<C: FrameController> Frame<C> {
    /// The dispatcher worker messages reach the controller through; each
    /// runs under `label(&msg)`.
    pub fn dispatcher(
        self: &Rc<Self>,
        label: fn(&C::Msg) -> &'static str,
    ) -> Arc<MacDispatcher<C::Msg>> {
        let weak = Rc::downgrade(self);
        let dispatcher = MacDispatcher::new(move |queue| {
            weak.upgrade()
                .is_none_or(|f| f.shell.drain(queue, label, C::handle))
        });
        *self.dispatcher.borrow_mut() = Some(Arc::clone(&dispatcher));
        dispatcher
    }

    /// Puts the controller in and starts the panic-storm quit, the log
    /// listener and, after the first display, the watchdog.
    pub fn install(self: &Rc<Self>, controller: C) {
        self.shell.install(controller);
        let weak = Rc::downgrade(self);
        self.shell.on_panic_storm(move || {
            let weak = weak.clone();
            wake::later(move || {
                if let Some(f) = weak.upgrade() {
                    f.close_window();
                }
            });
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
        // Two run-loop turns: the first displays the window, a one-time
        // cost the watchdog would report as a stall.
        let weak = Rc::downgrade(self);
        wake::later(move || {
            wake::later(move || {
                if let Some(f) = weak.upgrade() {
                    f.start_watchdog();
                }
            });
        });
    }

    fn start_watchdog(&self) {
        let probe = Arc::new(Probe::default());
        let ran = Arc::clone(&probe);
        let post: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let ran = Arc::clone(&ran);
            DispatchQueue::main().exec_async(move || {
                ran.ran(Instant::now());
            });
        });
        let crumbs = self.shell.crumbs();
        self.shell
            .with("start-watchdog", |c| c.start_watchdog(probe, crumbs, post));
    }
}

/// A program window [`run`] starts.
pub trait MainWindow: 'static {
    /// Closes the window through the ordered quit and ends the run loop.
    fn close_window(&self);
    /// How the program stopped.
    fn stop(&self) -> Stop;
}

/// Runs the AppKit program `program`; `build` builds its window over the
/// loaded settings and shows it. The exit code is 0 after a clean quit, 1
/// after a forced one, 2 for a bad command line.
pub fn run<F: Fields, W: MainWindow>(program: Program, build: fn(Startup<F>) -> Rc<W>) -> ExitCode {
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
    if let Err(e) = logs::install(program, &settings.log_dir()) {
        eprintln!("{name}: {e}");
    }
    if let Err(e) = dumps {
        warn!("{e}");
    }
    let mut startup = qconvoy_app::load::<F>(program, settings);
    if startup.prefs.debug_log_file
        && let Some(Err(e)) = logs::get().map(|l| l.set_debug_file(true))
    {
        warn!("{e}");
    }
    info!("{name} {} starting", env!("CARGO_PKG_VERSION"));
    let app = sys::app();
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    startup.runtime = lifecycle::runtime();
    let window = build(startup);
    let weak = Rc::downgrade(&window);
    // A Dock Quit, a logout or a shutdown: the ordered quit runs, then
    // AppKit ends the process.
    let delegate = AppDelegate::new(move || {
        if let Some(w) = weak.upgrade() {
            w.close_window();
        }
    });
    sys::set_app_delegate(&delegate);
    lifecycle::watch_signals(Rc::downgrade(&window), W::close_window);
    // `activate` needs macOS 14; the targets start at 10.12 and 11.
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    app.run();
    let code = lifecycle::exit_code(Some(window.stop()));
    drop(window);
    drop(delegate);
    info!("stopped, exit code {code}");
    log::logger().flush();
    ExitCode::from(code)
}
