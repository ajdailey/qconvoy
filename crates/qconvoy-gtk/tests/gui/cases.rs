//! The display-test runner: every case on the main thread, in order.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::ExitCode;

use gtk4::gdk;
use qconvoy_app::keymap::Program;

use super::harness::TempDir;
use super::{
    about_cases, allow_cases, cap_cases, focus_cases, indicator_cases, layout_cases, receive_cases,
    send_cases,
};

pub fn main() -> ExitCode {
    let display = std::env::var_os("DISPLAY").filter(|v| !v.is_empty());
    let wayland = std::env::var_os("WAYLAND_DISPLAY").filter(|v| !v.is_empty());
    if display.is_none() && wayland.is_none() {
        println!("gui: skipped, no display (run under xvfb-run -a)");
        return ExitCode::SUCCESS;
    }
    if display.is_some() {
        gdk::set_allowed_backends("x11");
    }
    // The logger's ring holds the watchdog's lines for the watchdog case;
    // it writes no file unless Debug Log File is on.
    let logs = TempDir::new("logs");
    if let Err(e) = qconvoy_app::logs::install(Program::Send, logs.path()) {
        println!("gui: logger not installed: {e}");
    }
    if let Err(e) = gtk4::init() {
        println!("gui: skipped, GTK did not start: {e}");
        return ExitCode::SUCCESS;
    }
    // A case reads a frame once it has painted; a style transition would
    // still be part way through it.
    if let Some(settings) = gtk4::Settings::default() {
        settings.set_gtk_enable_animations(false);
    }
    let cases: [(&str, fn()); 38] = [
        // First: only the process's first window pays the one-time cost.
        (
            "the_watchdog_starts_after_the_first_frame",
            send_cases::the_watchdog_starts_after_the_first_frame,
        ),
        (
            "enablement_renders_from_the_controller",
            send_cases::enablement_renders_from_the_controller,
        ),
        (
            "menus_and_accelerators_cover_the_keymap",
            send_cases::menus_and_accelerators_cover_the_keymap,
        ),
        (
            "theme_switches_at_run_time_and_reinks_icons",
            send_cases::theme_switches_at_run_time_and_reinks_icons,
        ),
        (
            "busy_cursor_follows_the_busy_count_and_rows_render",
            send_cases::busy_cursor_follows_the_busy_count_and_rows_render,
        ),
        (
            "a_menu_item_run_from_the_bar_returns_the_focus",
            send_cases::a_menu_item_run_from_the_bar_returns_the_focus,
        ),
        (
            "escape_in_a_search_field_closes_its_window",
            send_cases::escape_in_a_search_field_closes_its_window,
        ),
        (
            "context_keys_are_bound_and_open_the_menu",
            send_cases::context_keys_are_bound_and_open_the_menu,
        ),
        (
            "about_opens_with_the_program_icon",
            send_cases::about_opens_with_the_program_icon,
        ),
        (
            "licenses_open_inside_the_task_bound",
            about_cases::licenses_open_inside_the_task_bound,
        ),
        (
            "the_update_channel_fits_its_widest_item_and_a_change_rechecks",
            about_cases::the_update_channel_fits_its_widest_item_and_a_change_rechecks,
        ),
        (
            "row_drag_moves_rows_through_the_controller",
            send_cases::row_drag_moves_rows_through_the_controller,
        ),
        (
            "a_row_reads_as_file_state_and_progress",
            send_cases::a_row_reads_as_file_state_and_progress,
        ),
        (
            "a_keyboard_move_announces_the_new_position",
            send_cases::a_keyboard_move_announces_the_new_position,
        ),
        (
            "the_table_menu_opens_below_the_focused_row",
            send_cases::the_table_menu_opens_below_the_focused_row,
        ),
        (
            "lists_at_the_profile_cap_open_within_the_task_bound",
            send_cases::lists_at_the_profile_cap_open_within_the_task_bound,
        ),
        (
            "receive_fields_and_enablement_render_from_the_controller",
            receive_cases::receive_fields_and_enablement_render_from_the_controller,
        ),
        (
            "the_allow_row_shows_an_entry_error_and_disables_receive",
            allow_cases::the_allow_row_shows_an_entry_error_and_disables_receive,
        ),
        (
            "every_placeholder_reads_at_4_5_to_1_in_both_themes",
            allow_cases::every_placeholder_reads_at_4_5_to_1_in_both_themes,
        ),
        (
            "errors_and_the_link_read_at_4_5_to_1_across_a_theme_switch",
            allow_cases::errors_and_the_link_read_at_4_5_to_1_across_a_theme_switch,
        ),
        (
            "a_long_staging_placeholder_ends_in_an_ellipsis",
            allow_cases::a_long_staging_placeholder_ends_in_an_ellipsis,
        ),
        (
            "a_busy_worker_shows_busy_with_receive_disabled",
            receive_cases::a_busy_worker_shows_busy_with_receive_disabled,
        ),
        (
            "a_key_file_dropped_on_the_key_field_is_read",
            receive_cases::a_key_file_dropped_on_the_key_field_is_read,
        ),
        (
            "a_receive_menu_item_returns_the_focus",
            receive_cases::a_receive_menu_item_returns_the_focus,
        ),
        (
            "the_received_log_keeps_its_cap_and_its_menu",
            receive_cases::the_received_log_keeps_its_cap_and_its_menu,
        ),
        (
            "the_receiver_runs_and_the_ordered_quit_leaves_no_thread",
            receive_cases::the_receiver_runs_and_the_ordered_quit_leaves_no_thread,
        ),
        (
            "manage_profiles_renders_its_buttons_from_the_controller",
            receive_cases::manage_profiles_renders_its_buttons_from_the_controller,
        ),
        (
            "the_indicator_shows_the_controller_state",
            indicator_cases::the_indicator_shows_the_controller_state,
        ),
        (
            "no_button_mnemonic_matches_a_menu_bar_mnemonic",
            receive_cases::no_button_mnemonic_matches_a_menu_bar_mnemonic,
        ),
        (
            "every_command_has_a_handler_in_both_programs",
            receive_cases::every_command_has_a_handler_in_both_programs,
        ),
        (
            "the_ordered_quit_leaves_no_worker",
            send_cases::the_ordered_quit_leaves_no_worker,
        ),
        (
            "sigterm_closes_the_window_through_the_ordered_quit",
            send_cases::sigterm_closes_the_window_through_the_ordered_quit,
        ),
        (
            "receive_rows_share_heights_columns_and_wrap",
            layout_cases::receive_rows_share_heights_columns_and_wrap,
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
            "a_partial_removal_at_the_row_cap_keeps_the_task_bound",
            cap_cases::a_partial_removal_at_the_row_cap_keeps_the_task_bound,
        ),
        (
            "receive_and_stop_hand_the_focus_to_each_other",
            focus_cases::receive_and_stop_hand_the_focus_to_each_other,
        ),
        (
            "send_and_cancel_hand_the_focus_to_each_other",
            focus_cases::send_and_cancel_hand_the_focus_to_each_other,
        ),
    ];
    // Name filters, as libtest takes them: every argument that is not an
    // option; a case runs when its name contains one, or when none is given.
    let filters: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with('-'))
        .collect();
    let (mut passed, mut failed) = (0, 0);
    for (name, case) in cases {
        if !filters.is_empty() && !filters.iter().any(|f| name.contains(f.as_str())) {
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
