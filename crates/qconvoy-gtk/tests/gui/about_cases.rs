//! Help > Licenses with the full third-party text, and the update dialog.

use std::time::{Duration, Instant};

use gtk4::prelude::*;
use qconvoy_app::prefs::Channel;
use qconvoy_app::{about, catalog, keymap};

use super::harness::*;
use super::send_cases::{fixture, fixture_with};

pub fn licenses_open_inside_the_task_bound() {
    let f = fixture("licenses");
    let title = keymap::display(catalog::LICENSES);
    for run in ["first", "second"] {
        let t = Instant::now();
        qconvoy_gtk::dialogs::text_window(&f.app.frame.window, &title, &about::licenses());
        let open = t.elapsed();
        let turn = slowest_turn(Duration::from_millis(400));
        let w = toplevel(&title).unwrap();
        println!("gui: {run} Licenses open {open:?}, longest turn after it {turn:?}");
        if !cfg!(debug_assertions) {
            assert!(
                open.max(turn) < TASK_BOUND,
                "Licenses took {:?}",
                open.max(turn)
            );
        }
        w.close();
        pump(Duration::from_millis(50));
    }
}

fn update_dialog() -> Option<(gtk4::Window, gtk4::DropDown)> {
    let w = toplevel(catalog::UPDATE_TITLE)?;
    let mut all = Vec::new();
    descendants(w.upcast_ref(), &mut all);
    let channel = all
        .iter()
        .find_map(|d| d.downcast_ref::<gtk4::DropDown>().cloned())?;
    Some((w, channel))
}

pub fn the_update_channel_fits_its_widest_item_and_a_change_rechecks() {
    let held = held_fetch();
    held.release();
    let fetch = held.clone();
    let f = fixture_with("update-dialog", |s| s.fetch = fetch);
    WidgetExt::activate_action(&f.app.frame.window, "win.check-for-updates", None).unwrap();
    assert!(pump_until(Duration::from_secs(5), || update_dialog().is_some()));
    let (w, channel) = update_dialog().unwrap();
    assert_eq!(channel.selected(), 0);
    // A drop-down beside it showing only the longest item.
    let reference = gtk4::DropDown::from_strings(&[catalog::channel(Channel::Testing)]);
    channel
        .parent()
        .and_downcast::<gtk4::Box>()
        .unwrap()
        .append(&reference);
    let (_, natural, _, _) = reference.measure(gtk4::Orientation::Horizontal, -1);
    assert!(
        channel.width_request() >= natural,
        "{} < {natural}",
        channel.width_request()
    );
    // A channel change closes the dialog and opens the new channel's result.
    channel.set_selected(1);
    assert!(pump_until(Duration::from_secs(5), || update_dialog()
        .is_some_and(|(n, _)| n != w)));
    let (next, channel) = update_dialog().unwrap();
    assert!(!w.is_visible());
    assert_eq!(channel.selected(), 1);
    next.close();
    pump(Duration::from_millis(50));
}
