//! The program's [`run`]: settings, logger, process setup, the window, the
//! message loop, the exit code.

use std::cell::Ref;
use std::process::ExitCode;
use std::rc::Rc;

use log::{info, warn};
use qconvoy_app::about::Runtime;
use qconvoy_app::fields::Fields;
use qconvoy_app::keymap::Program;
use qconvoy_app::{Startup, launch, logs};

use crate::shell::Stop;
use crate::sys::window::{self, Accel};
use crate::sys::{Hwnd, process, theme};

/// A program window [`run`] starts.
pub trait MainWindow: 'static {
    /// The main window.
    fn window(&self) -> Hwnd;
    /// Its accelerator table.
    fn accel(&self) -> Ref<'_, Option<Accel>>;
    /// How the program stopped.
    fn stop(&self) -> Stop;
}

/// The OS version and toolkit About shows.
pub fn runtime() -> Runtime {
    Runtime {
        os_version: theme::os_version(),
        toolkit: "Win32".to_string(),
    }
}

/// Runs the Win32 program `program`; `build` builds its window over the
/// loaded settings. The exit code is 0 after a clean quit, 1 after a forced
/// one, 2 for a bad command line.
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
    info!("{name} {} starting", qconvoy_app::about::build_version());
    process::init();
    startup.runtime = runtime();
    let app = build(startup);
    let hwnd = app.window();
    hwnd.show(true);
    process::watch_console(hwnd);
    {
        let accel = app.accel();
        window::run_loop(hwnd, accel.as_ref());
    }
    let code = match app.stop() {
        Stop::Forced => 1,
        Stop::Clean | Stop::Running => 0,
    };
    drop(app);
    info!("stopped, exit code {code}");
    log::logger().flush();
    // Last: Windows ends the process once a held console handler returns.
    process::stop_finished();
    ExitCode::from(code)
}
