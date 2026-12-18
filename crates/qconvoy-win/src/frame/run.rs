//! The program's [`run`]: settings, logger, process setup, the window, the
//! message loop, the exit code.

use std::cell::Ref;
use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;
use std::rc::Rc;

use log::{info, warn};
use qconvoy_app::about::Runtime;
use qconvoy_app::fields::Fields;
use qconvoy_app::keymap::Program;
use qconvoy_app::launch::Settings;
use qconvoy_app::{Startup, catalog, launch, logs};

use crate::shell::Stop;
use crate::sys::window::{self, Accel};
use crate::sys::{Hwnd, message, process, svg, theme};

/// A program window [`run`] starts.
pub trait MainWindow: 'static {
    /// The main window.
    fn window(&self) -> Hwnd;
    /// Its accelerator table.
    fn accel(&self) -> Ref<'_, Option<Accel>>;
    /// How the program stopped.
    fn stop(&self) -> Stop;
}

/// Reports a command line the program rejects, before any window exists.
pub trait Notice {
    /// Shows `text` under `title` and returns once the operator dismisses it.
    fn show(&self, title: &str, text: &str);
}

/// The [`Notice`] [`run`] uses: a modal error box.
pub struct ErrorBox;

impl Notice for ErrorBox {
    fn show(&self, title: &str, text: &str) {
        message::error_box(title, text);
    }
}

/// The settings for the command line `args` of `program`, the program name
/// left out. When `args` is rejected, prints the reason and usage to stderr,
/// shows the same text through `notice` under the program's display name,
/// and returns `None`: the program then exits 2.
pub fn start(
    program: Program,
    args: impl IntoIterator<Item = OsString>,
    install_dir: &Path,
    notice: &dyn Notice,
) -> Option<Settings> {
    match launch::resolve(logs::program_name(program), args, install_dir) {
        Ok(s) => Some(s),
        Err(e) => {
            eprintln!("{e}");
            notice.show(catalog::title(program), &e);
            None
        }
    }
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
/// one, 2 for a bad command line, which [`start`] reports in an error box.
pub fn run<F: Fields, W: MainWindow>(program: Program, build: fn(Startup<F>) -> Rc<W>) -> ExitCode {
    let name = logs::program_name(program);
    let dumps = launch::disable_core_dumps();
    let args = std::env::args_os().skip(1);
    let Some(settings) = start(program, args, &launch::install_dir(), &ErrorBox) else {
        return ExitCode::from(2);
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
    svg::release();
    info!("stopped, exit code {code}");
    log::logger().flush();
    // Last: Windows ends the process once a held console handler returns.
    process::stop_finished();
    ExitCode::from(code)
}
