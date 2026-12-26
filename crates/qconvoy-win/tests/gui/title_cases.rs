//! Win32 cases of the title bars of modal dialogs through app-mode
//! changes, of a pop-up menu open at a switch, and of the icons of the
//! move commands.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use qconvoy_app::keymap::CommandId;
use qconvoy_app::prefs::Theme;
use qconvoy_win::frame::{Frame, FrameController};
use qconvoy_win::icons::{self, Icon};
use qconvoy_win::sys::menu::{self, Menu};
use qconvoy_win::sys::{Hwnd, dark, menubar, theme};

use super::harness::*;

pub const CASES: [(&str, fn()); 3] = [
    (
        "dialog_title_bars_follow_every_app_mode_change",
        dialog_title_bars_follow_every_app_mode_change,
    ),
    (
        "a_switch_closes_an_open_pop_up_menu",
        a_switch_closes_an_open_pop_up_menu,
    ),
    (
        "move_commands_draw_the_arrow_icons",
        move_commands_draw_the_arrow_icons,
    ),
];

const SWITCHES: usize = 20;
const DARK_MAX: f64 = 0.3;
const LIGHT_MIN: f64 = 0.65;

const DIALOGS: [CommandId; 6] = [
    CommandId::KeyboardShortcuts,
    CommandId::CommandPalette,
    CommandId::ShowLog,
    CommandId::CommandLineOptions,
    CommandId::About,
    CommandId::ManageProfiles,
];

/// Resets the simulated app mode when a case ends, failed or not.
struct SimulatedMode;

impl Drop for SimulatedMode {
    fn drop(&mut self) {
        qconvoy_win::theme::simulate_system(None);
    }
}

fn open_dialog(dialogs: &RefCell<Vec<Hwnd>>, open: impl FnOnce()) -> Hwnd {
    let live = || -> Vec<Hwnd> {
        dialogs
            .borrow()
            .iter()
            .copied()
            .filter(|d| d.exists())
            .collect()
    };
    let before = live();
    open();
    assert!(pump_until(Duration::from_secs(5), || live().len() > before.len()));
    live().into_iter().find(|d| !before.contains(d)).unwrap()
}

/// Counts of one program's switches: steps, screen reads, failures.
#[derive(Default)]
struct Tally {
    steps: usize,
    screen: usize,
    wrong: Vec<String>,
}

/// Opens each modal dialog over `frame`'s window, shows it on top, and turns
/// the simulated app mode [`SWITCHES`] times, sending `WM_SETTINGCHANGE` to
/// the window and the dialog as Windows' broadcast does; after each, waits
/// for the dialog's title attribute and its title bar on screen where the
/// runner shows it, then reads the active window once the switch's queued
/// tasks ran.
fn switch_with_each_dialog<C: FrameController>(
    name: &str,
    frame: &Frame<C>,
    run: &dyn Fn(CommandId),
    tally: &mut Tally,
) {
    for id in DIALOGS {
        let d = open_dialog(&frame.dialogs, || run(id));
        menubar::show_on_top(d);
        d.activate();
        drain(frame);
        let active = Hwnd::active();
        for i in 0..SWITCHES {
            let dark_side = i % 2 == 0;
            qconvoy_win::theme::simulate_system(Some(dark_side));
            dark::send_color_set_change(frame.window);
            dark::send_color_set_change(d);
            tally.steps += 1;
            let what = format!("{name} {id:?} switch {i} to dark {dark_side}");
            let wrong = || {
                let mut wrong = Vec::new();
                if theme::dark_title(d) != dark_side {
                    wrong.push(format!("{what}: attribute"));
                }
                if let Some(l) = theme::title_luminance(d)
                    && ((dark_side && l > DARK_MAX) || (!dark_side && l < LIGHT_MIN))
                {
                    wrong.push(format!("{what}: title reads {l:.2}"));
                }
                wrong
            };
            // After a wrong step the rest are read at once, so a broken
            // switch fails within one bound.
            let bound = if tally.wrong.is_empty() {
                WAIT
            } else {
                Duration::ZERO
            };
            pump_until(bound, || wrong().is_empty());
            tally.wrong.extend(wrong());
            if theme::title_luminance(d).is_some() {
                tally.screen += 1;
            }
            drain(frame);
            if Hwnd::active() != active {
                tally.wrong.push(format!("{what}: activation moved"));
            }
        }
        d.close();
        wait_for(|| holds(d.exists(), false, &format!("{name} {id:?} dialog")));
    }
}

fn dialog_title_bars_follow_every_app_mode_change() {
    let _reset = SimulatedMode;
    qconvoy_win::theme::simulate_system(Some(false));
    let mut tally = Tally::default();
    {
        let r = fixture_with("title-receive", Theme::System);
        let run = |id| r.app.run_command(id);
        switch_with_each_dialog("Receive", &r.app.frame, &run, &mut tally);
    }
    {
        let s = send_fixture_with("title-send", Theme::System);
        let run = |id| s.app.run_command(id);
        switch_with_each_dialog("Send", &s.app.frame, &run, &mut tally);
    }
    println!(
        "  {} switches, {} title bars read from the screen, {} wrong",
        tally.steps,
        tally.screen,
        tally.wrong.len()
    );
    assert!(tally.wrong.is_empty(), "{:#?}", tally.wrong);
}

/// A switch from the app mode while a pop-up menu is open closes it.
fn a_switch_closes_an_open_pop_up_menu() {
    let _reset = SimulatedMode;
    qconvoy_win::theme::simulate_system(Some(false));
    let r = fixture_with("menu-close", Theme::System);
    let main = r.app.frame.window;
    menubar::show_on_top(main);
    main.activate();
    drain(&r.app.frame);
    let menu = Menu::of(main)
        .and_then(|bar| bar.sub(0))
        .expect("a File menu");
    // The switch arrives through the menu's own loop; a 5 s timer closes
    // the menu if the switch does not.
    let was_open = Rc::new(Cell::new(false));
    let seen = Rc::clone(&was_open);
    menu::run_after(
        200,
        Box::new(move || {
            seen.set(menu::menu_open());
            qconvoy_win::theme::simulate_system(Some(true));
            dark::send_color_set_change(main);
        }),
    );
    menu::run_after(5000, Box::new(menu::close_open_menu));
    let start = Instant::now();
    let (x, y) = main.to_screen(10, 10);
    let _ = menu.track(main, x, y);
    let took = start.elapsed();
    // windows-11-arm shows no window on its screen, and the menu does not
    // enter its loop there.
    if !was_open.get() {
        println!("  skipped: the menu did not open on this runner");
        return;
    }
    println!("  the menu closed after {} ms", took.as_millis());
    assert!(
        took < Duration::from_secs(4),
        "the switch left the menu open"
    );
    wait_for(|| holds(theme::dark_title(main), true, "the window's dark title"));
}

fn move_commands_draw_the_arrow_icons() {
    for (id, icon) in [
        (CommandId::MoveUp, Icon::MoveUp),
        (CommandId::MoveDown, Icon::MoveDown),
        (CommandId::MoveToTop, Icon::MoveTop),
        (CommandId::MoveToBottom, Icon::MoveBottom),
    ] {
        assert_eq!(icons::for_command(id, None), icon, "{id:?}");
        for dark_ink in [false, true] {
            let px = icons::pixels(icon, dark_ink, 16).unwrap();
            assert!(px.visible(), "{icon:?} has no ink");
        }
    }
}
