//! Win32 cases of the UI icon wait: a theme switch, a context menu and a new
//! icon size while the icon cache lacks its pixels render no icon on the UI
//! thread and apply the icons when the worker's render lands, also after a
//! panicked render.

use std::time::Duration;

use qconvoy_app::keymap::CommandId;
use qconvoy_win::icons::{Icon, Icons};
use qconvoy_win::theme::Palette;

use super::harness::*;

pub const CASES: [(&str, fn()); 4] = [
    (
        "a_switch_before_the_icons_render_waits_for_them",
        a_switch_before_the_icons_render_waits_for_them,
    ),
    (
        "a_context_menu_while_the_icons_wait_renders_none",
        a_context_menu_while_the_icons_wait_renders_none,
    ),
    (
        "a_new_icon_size_waits_for_its_render",
        a_new_icon_size_waits_for_its_render,
    ),
    (
        "a_panicked_icon_render_lets_the_next_switch_render",
        a_panicked_icon_render_lets_the_next_switch_render,
    ),
];

/// A switch while the cache lacks its icons renders none on the UI thread;
/// they apply when the worker's render lands. An empty cache stands in for a
/// render still running on a loaded runner, where re-rendering every icon on
/// the UI thread took 214 ms.
fn a_switch_before_the_icons_render_waits_for_them() {
    let f = fixture("icons-wait");
    let frame = &f.app.frame;
    let icons = || frame.current.icons();
    assert!(
        pump_until(Duration::from_secs(10), || icons().render().is_none()),
        "the worker's render did not arrive"
    );
    let menus_dark = qconvoy_win::theme::menus_dark();
    let old = frame.current.replace(
        Palette::new(false),
        Icons::new(false, menus_dark, frame.window.dpi()),
    );
    let before = icons().ui_renders();
    f.app.run_command(CommandId::ThemeDark);
    pump(Duration::from_millis(20));
    assert!(icons().dark());
    assert_eq!(
        icons().ui_renders(),
        before,
        "icons rendered on the UI thread"
    );
    // Every pixel square of both inks, then the menu bitmaps and button
    // icons made from them once the switch applies.
    let side = usize::try_from(icons().side()).unwrap();
    let pixels = side * side * 4 * Icon::ALL.len() * 2;
    assert!(
        pump_until(Duration::from_secs(30), || icons().ready()
            && icons().bytes() > pixels),
        "the icons were not applied when the render landed"
    );
    assert_eq!(
        icons().ui_renders(),
        before,
        "icons rendered on the UI thread"
    );
    drop(f);
    drop(old);
}

/// The pixel bytes of every icon in both inks: a cache holding more has made
/// menu bitmaps or button icons from them.
fn all_pixels(icons: &Icons) -> usize {
    let side = usize::try_from(icons.side()).unwrap();
    side * side * 4 * Icon::ALL.len() * 2
}

/// A context menu opened while a switch waits for the worker's render
/// shows its items without the icons the cache lacks; once the render
/// lands, every item has its icon.
fn a_context_menu_while_the_icons_wait_renders_none() {
    let f = fixture("icons-context");
    let frame = &f.app.frame;
    let icons = || frame.current.icons();
    assert!(
        pump_until(Duration::from_secs(30), || icons().render().is_none()),
        "the worker's render did not arrive"
    );
    let old = frame.current.replace(
        Palette::new(false),
        Icons::new(false, qconvoy_win::theme::menus_dark(), frame.window.dpi()),
    );
    f.app.run_command(CommandId::ThemeDark);
    let context = || {
        qconvoy_win::menus::context(
            &frame.commands,
            &qconvoy_win::receive::CONTEXT,
            &frame.states(),
            &icons(),
        )
        .items()
    };
    let items = context();
    assert!(!items.is_empty());
    assert_eq!(icons().ui_renders(), 0, "icons rendered on the UI thread");
    assert!(
        pump_until(Duration::from_secs(30), || icons().ready()),
        "the worker's render did not arrive"
    );
    assert!(
        context().iter().all(|i| i.bitmap),
        "a context menu item has no icon after the render"
    );
    assert_eq!(icons().ui_renders(), 0, "icons rendered on the UI thread");
    drop(f);
    drop(old);
}

/// A DPI change that gives another icon size keeps the old icons and
/// applies the new size when the worker's render of it lands. Icons of
/// twice the DPI stand in for the size before the change.
fn a_new_icon_size_waits_for_its_render() {
    let f = fixture("icons-size");
    let frame = &f.app.frame;
    let icons = || frame.current.icons();
    assert!(
        pump_until(Duration::from_secs(30), || icons().render().is_none()),
        "the worker's render did not arrive"
    );
    let side = icons().side();
    let dpi = frame.window.dpi();
    let old = frame.current.replace(
        Palette::new(false),
        Icons::new(false, qconvoy_win::theme::menus_dark(), dpi * 2),
    );
    assert_ne!(icons().side(), side);
    frame.rebuild_ui();
    assert_eq!(icons().side(), side);
    assert_eq!(icons().ui_renders(), 0, "icons rendered on the UI thread");
    assert!(
        pump_until(Duration::from_secs(30), || icons().ready()
            && icons().bytes() > all_pixels(&icons())),
        "the icons were not applied when the render landed"
    );
    assert_eq!(icons().ui_renders(), 0, "icons rendered on the UI thread");
    drop(f);
    drop(old);
}

/// A panic in the icon worker ends the render, so the next switch that
/// finds icons missing starts another and applies it.
fn a_panicked_icon_render_lets_the_next_switch_render() {
    let f = fixture("icons-panic");
    let frame = &f.app.frame;
    let icons = || frame.current.icons();
    assert!(
        pump_until(Duration::from_secs(30), || icons().render().is_none()
            && !frame.icons_rendering()),
        "the worker's render did not arrive"
    );
    let old = frame.current.replace(
        Palette::new(false),
        Icons::new(false, qconvoy_win::theme::menus_dark(), frame.window.dpi()),
    );
    frame.start_icon_render(|_| panic!("icon render panic raised by the test"));
    assert!(frame.icons_rendering());
    assert!(
        pump_until(Duration::from_secs(30), || !frame.icons_rendering()),
        "the panicked render was never ended"
    );
    f.app.run_command(CommandId::ThemeDark);
    assert!(
        pump_until(Duration::from_secs(30), || icons().ready()
            && icons().bytes() > all_pixels(&icons())),
        "the switch after the panic did not apply its icons"
    );
    assert_eq!(icons().ui_renders(), 0, "icons rendered on the UI thread");
    drop(f);
    drop(old);
}
