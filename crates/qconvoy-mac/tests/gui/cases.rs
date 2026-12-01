//! The display-test runner: every case on the main thread, in order.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::ExitCode;

use objc2_app_kit::NSApplicationActivationPolicy;
use qconvoy_app::keymap::Program;
use qconvoy_mac::sys;

use super::harness::TempDir;
use super::{layout_cases, plumbing_cases, receive_cases, shot_cases};

pub fn main() -> ExitCode {
    // The logger's ring holds the watchdog's lines for the watchdog case;
    // it writes no file unless Debug Log File is on.
    let logs = TempDir::new("logs");
    if let Err(e) = qconvoy_app::logs::install(Program::Receive, logs.path()) {
        println!("gui: logger not installed: {e}");
    }
    let app = sys::app();
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    app.finishLaunching();
    let cases: [(&str, fn()); 17] = [
        // First: only the process's first window pays the one-time cost.
        (
            "the_watchdog_starts_after_the_first_display",
            plumbing_cases::the_watchdog_starts_after_the_first_display,
        ),
        (
            "menus_cover_the_keymap",
            plumbing_cases::menus_cover_the_keymap,
        ),
        (
            "theme_switches_at_run_time",
            plumbing_cases::theme_switches_at_run_time,
        ),
        (
            "a_busy_worker_shows_busy_with_receive_disabled",
            plumbing_cases::a_busy_worker_shows_busy_with_receive_disabled,
        ),
        (
            "about_opens_with_the_program_icon",
            plumbing_cases::about_opens_with_the_program_icon,
        ),
        (
            "every_command_has_a_handler",
            plumbing_cases::every_command_has_a_handler,
        ),
        (
            "the_palette_filters_and_runs_a_command",
            plumbing_cases::the_palette_filters_and_runs_a_command,
        ),
        (
            "settings_run_their_commands",
            plumbing_cases::settings_run_their_commands,
        ),
        (
            "receive_fields_and_enablement_render_from_the_controller",
            receive_cases::receive_fields_and_enablement_render_from_the_controller,
        ),
        (
            "the_received_log_keeps_its_cap_and_its_menu",
            receive_cases::the_received_log_keeps_its_cap_and_its_menu,
        ),
        (
            "the_receiver_runs_and_the_indicator_follows",
            receive_cases::the_receiver_runs_and_the_indicator_follows,
        ),
        (
            "manage_profiles_renders_its_buttons_from_the_controller",
            receive_cases::manage_profiles_renders_its_buttons_from_the_controller,
        ),
        (
            "receive_and_stop_hand_the_focus_to_each_other",
            receive_cases::receive_and_stop_hand_the_focus_to_each_other,
        ),
        (
            "the_ordered_quit_is_clean_and_idempotent",
            plumbing_cases::the_ordered_quit_is_clean_and_idempotent,
        ),
        (
            "sigterm_closes_the_window_through_the_ordered_quit",
            plumbing_cases::sigterm_closes_the_window_through_the_ordered_quit,
        ),
        (
            "receive_rows_share_heights_columns_and_wrap",
            layout_cases::receive_rows_share_heights_columns_and_wrap,
        ),
        (
            "every_window_in_both_themes",
            shot_cases::every_window_in_both_themes,
        ),
    ];
    // A name filter, as libtest takes one: the first argument that is not
    // an option.
    let filter: Option<String> = std::env::args().skip(1).find(|a| !a.starts_with('-'));
    let (mut passed, mut failed) = (0, 0);
    for (name, case) in cases {
        if filter.as_deref().is_some_and(|f| !name.contains(f)) {
            continue;
        }
        match catch_unwind(AssertUnwindSafe(case)) {
            Ok(()) => {
                println!("test {name} ... ok");
                passed += 1;
            }
            Err(_) => {
                println!("test {name} ... FAILED");
                failed += 1;
            }
        }
    }
    println!(
        "test result: {}. {passed} passed; {failed} failed",
        if failed == 0 { "ok" } else { "FAILED" },
    );
    if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
