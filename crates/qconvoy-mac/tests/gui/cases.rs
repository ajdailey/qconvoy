//! The display-test runner: every case on the main thread, in order.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::ExitCode;

use objc2::rc::autoreleasepool;
use objc2_app_kit::NSApplicationActivationPolicy;
use qconvoy_app::keymap::Program;
use qconvoy_mac::sys;

use super::harness::TempDir;
use super::{
    about_cases, allow_cases, cap_cases, disabled_icon_cases, layout_cases, leak_cases,
    placeholder_cases, plumbing_cases, receive_cases, send_cases, shot_cases, watch_cases,
    zoom_cases,
};

pub fn main() -> ExitCode {
    // The logger's ring holds the watchdog's lines for the watchdog case;
    // it writes no file unless Debug Log File is on.
    let logs = TempDir::new("logs");
    if let Err(e) = qconvoy_app::logs::install(Program::Receive, logs.path()) {
        println!("gui: logger not installed: {e}");
    }
    sys::print_exceptions();
    let app = sys::app();
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    app.finishLaunching();
    let cases: [(&str, fn()); 45] = [
        // First: only the process's first window pays the one-time cost.
        (
            "the_watchdog_starts_after_the_first_display",
            plumbing_cases::the_watchdog_starts_after_the_first_display,
        ),
        (
            "the_first_display_is_laid_out",
            layout_cases::the_first_display_is_laid_out,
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
            "about_lays_out_the_icon_beside_its_column",
            about_cases::about_lays_out_the_icon_beside_its_column,
        ),
        (
            "licenses_open_inside_the_task_bound",
            about_cases::licenses_open_inside_the_task_bound,
        ),
        (
            "closed_dialogs_are_freed",
            leak_cases::closed_dialogs_are_freed,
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
            "preferences_run_their_commands",
            plumbing_cases::preferences_run_their_commands,
        ),
        (
            "the_allow_row_shows_an_entry_error_and_disables_receive",
            allow_cases::the_allow_row_shows_an_entry_error_and_disables_receive,
        ),
        (
            "every_colored_text_reads_at_4_5_to_1",
            placeholder_cases::every_colored_text_reads_at_4_5_to_1,
        ),
        (
            "disabled_icons_read_as_their_text_does",
            disabled_icon_cases::disabled_icons_read_as_their_text_does,
        ),
        (
            "a_long_staging_placeholder_is_cut_at_the_end",
            placeholder_cases::a_long_staging_placeholder_is_cut_at_the_end,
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
        (
            "send_fields_and_enablement_render_from_the_controller",
            send_cases::send_fields_and_enablement_render_from_the_controller,
        ),
        (
            "menus_cover_the_send_keymap",
            send_cases::menus_cover_the_send_keymap,
        ),
        (
            "rows_move_drop_and_remove_through_the_controller",
            send_cases::rows_move_drop_and_remove_through_the_controller,
        ),
        (
            "the_text_tab_queues_its_text_as_a_row",
            send_cases::the_text_tab_queues_its_text_as_a_row,
        ),
        (
            "the_indicator_follows_test_connection",
            send_cases::the_indicator_follows_test_connection,
        ),
        (
            "send_and_cancel_hand_the_focus_to_each_other",
            send_cases::send_and_cancel_hand_the_focus_to_each_other,
        ),
        (
            "send_rows_share_heights_columns",
            layout_cases::send_rows_share_heights_columns,
        ),
        (
            "the_send_table_at_its_row_cap_keeps_the_task_bound",
            cap_cases::the_send_table_at_its_row_cap_keeps_the_task_bound,
        ),
        (
            "the_send_window_in_both_themes",
            shot_cases::the_send_window_in_both_themes,
        ),
        (
            "a_zoom_grows_the_window_to_its_least_size",
            layout_cases::a_zoom_grows_the_window_to_its_least_size,
        ),
        (
            "button_bezels_span_their_row_at_each_zoom",
            zoom_cases::button_bezels_span_their_row_at_each_zoom,
        ),
        (
            "popup_text_centers_in_its_bezel",
            zoom_cases::popup_text_centers_in_its_bezel,
        ),
        (
            "table_rows_and_headers_follow_the_zoom",
            zoom_cases::table_rows_and_headers_follow_the_zoom,
        ),
        (
            "a_zoom_keeps_the_task_bound",
            zoom_cases::a_zoom_keeps_the_task_bound,
        ),
        (
            "return_closes_show_log_from_its_text",
            plumbing_cases::return_closes_show_log_from_its_text,
        ),
        (
            "window_tabbing_is_off",
            plumbing_cases::window_tabbing_is_off,
        ),
        (
            "every_window_sets_its_full_screen_role",
            plumbing_cases::every_window_sets_its_full_screen_role,
        ),
        (
            "a_disabled_button_shows_its_reason_on_hover",
            send_cases::a_disabled_button_shows_its_reason_on_hover,
        ),
        (
            "an_idle_window_runs_every_probe",
            plumbing_cases::an_idle_window_runs_every_probe,
        ),
        (
            "a_loop_waiting_in_its_own_mode_logs_no_stall",
            watch_cases::a_loop_waiting_in_its_own_mode_logs_no_stall,
        ),
    ];
    // Name filters, as libtest takes them: every argument that is not an
    // option; a case runs when its name holds any of them.
    let filters: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with('-'))
        .collect();
    let (mut passed, mut failed) = (0, 0);
    for (name, case) in cases {
        if !filters.is_empty() && !filters.iter().any(|f| name.contains(f.as_str())) {
            continue;
        }
        // The pool frees what the case autoreleased, as the run loop of
        // `NSApplication::run` does after each event.
        match autoreleasepool(|_| catch_unwind(AssertUnwindSafe(case))) {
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
    for line in qconvoy_app::parts::report() {
        println!("{line}");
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
