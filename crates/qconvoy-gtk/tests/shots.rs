//! The README and user guide screenshots, written by `scripts/screenshots.sh`.
//! With `QCONVOY_SCREENSHOTS` naming the `docs/images` directory and
//! `QCONVOY_SCREENSHOTS_DEMO` an empty directory for the mock files, the key
//! and both programs' settings, it opens both programs on one display and
//! writes every image. Without `QCONVOY_SCREENSHOTS` it does nothing, so the
//! gate runs it as an empty test.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[cfg(target_os = "linux")]
#[path = "shots/capture.rs"]
mod capture;
#[cfg(target_os = "linux")]
#[path = "shots/engines.rs"]
mod engines;
#[cfg(target_os = "linux")]
#[path = "gui/harness.rs"]
#[allow(dead_code)]
mod harness;
#[cfg(target_os = "linux")]
#[path = "shots/scenes.rs"]
mod scenes;

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    let Some(out) = std::env::var_os("QCONVOY_SCREENSHOTS") else {
        println!("shots: skipped, QCONVOY_SCREENSHOTS is not set");
        return std::process::ExitCode::SUCCESS;
    };
    let Some(demo) = std::env::var_os("QCONVOY_SCREENSHOTS_DEMO") else {
        eprintln!("shots: QCONVOY_SCREENSHOTS_DEMO is not set");
        return std::process::ExitCode::FAILURE;
    };
    if std::env::var_os("DISPLAY").is_none_or(|d| d.is_empty()) {
        eprintln!("shots: no X display; run scripts/screenshots.sh");
        return std::process::ExitCode::FAILURE;
    }
    gtk4::gdk::set_allowed_backends("x11");
    if let Err(e) = gtk4::init() {
        eprintln!("shots: GTK did not start: {e}");
        return std::process::ExitCode::FAILURE;
    }
    // A blinking caret would differ between runs, and a style transition
    // would draw part way through after a settled frame.
    if let Some(settings) = gtk4::Settings::default() {
        settings.set_gtk_cursor_blink(false);
        settings.set_gtk_enable_animations(false);
    }
    scenes::run(std::path::Path::new(&out), std::path::Path::new(&demo));
    std::process::ExitCode::SUCCESS
}

#[cfg(not(target_os = "linux"))]
fn main() {}
