//! Display cases of `qconvoy-send`.

use std::rc::Rc;
use std::time::Duration;

use gtk4::prelude::*;
use gtk4::{gio, glib};
use qconvoy_app::enablement::Reason;
use qconvoy_app::fields::SendFields;
use qconvoy_app::keymap::{self, KeyForm, Program};
use qconvoy_app::labels::{self, Control};
use qconvoy_app::send::{RowView, SendControl};
use qconvoy_app::view::SendView;
use qconvoy_app::watchdog;
use qconvoy_app::watchdog::record::{self, Kind, Mark};
use qconvoy_gtk::lifecycle::{self, Stop};
use qconvoy_gtk::menus;
use qconvoy_gtk::send::{self, App};

use super::harness::*;

thread_local! {
    // One registered application for every Send case: registering a second
    // one with the same id fails.
    static APP: gtk4::Application = {
        let app = gtk4::Application::builder()
            .application_id("io.github.ajdailey.qconvoy.SendTest")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gio::Cancellable::NONE).unwrap();
        app
    };
}

pub struct Fixture {
    pub _dir: TempDir,
    pub gtk_app: gtk4::Application,
    pub app: Rc<App>,
}

pub fn fixture(tag: &str) -> Fixture {
    fixture_with(tag, |_| {})
}

/// A shown Send window over settings `edit` changes first.
pub fn fixture_with(
    tag: &str,
    edit: impl FnOnce(&mut qconvoy_app::Startup<SendFields>),
) -> Fixture {
    let dir = TempDir::new(tag);
    let mut startup = qconvoy_app::load::<SendFields>(Program::Send, dir.settings());
    edit(&mut startup);
    let gtk_app = APP.with(Clone::clone);
    let app = send::build(&gtk_app, startup);
    show(&app.frame.window);
    Fixture {
        _dir: dir,
        gtk_app,
        app,
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.app.quit();
        self.app.frame.window.destroy();
        drain();
    }
}

pub fn enablement_renders_from_the_controller() {
    let f = fixture("enable");
    let w = &f.app.w;
    assert!(!w.send.is_sensitive());
    let want = labels::tooltip(
        Program::Send,
        Control::Send(SendControl::Send),
        KeyForm::Gtk,
        Err(Reason::NoHost),
    );
    assert_eq!(tooltip(&w.send), want);
    w.host.set_text("receiver.invalid");
    drain();
    let want = labels::tooltip(
        Program::Send,
        Control::Send(SendControl::Send),
        KeyForm::Gtk,
        Err(Reason::NoKey),
    );
    assert_eq!(tooltip(&w.send), want);
    // An enabled control's tooltip carries its keys in GTK's form.
    assert!(w.add_files.is_sensitive());
    assert_eq!(tooltip(&w.add_files), "Add files to send (Ctrl+O)");
    assert!(!w.cancel.is_sensitive());
    // The menu action follows the same state.
    let send = f.app.frame.window.lookup_action("send").unwrap();
    assert!(!send.is_enabled());
}

pub fn menus_and_accelerators_cover_the_keymap() {
    let f = fixture("menus");
    for c in keymap::commands(Program::Send) {
        let name = menus::action_name(c.id);
        let base = name.split("::").next().unwrap();
        assert!(f.app.frame.window.lookup_action(base).is_some(), "{name}");
        if let (true, Some(keys)) = (menus::is_accelerator(&c), c.keys) {
            let accels = f.gtk_app.accels_for_action(&format!("win.{name}"));
            assert!(
                accels.iter().any(|a| a.as_str() == menus::accel(keys)),
                "{name}: {accels:?}"
            );
        }
    }
    for c in keymap::commands(Program::Send) {
        if let Some(keys) = c.keys {
            let text = menus::accel(keys);
            assert!(gtk4::accelerator_parse(&text).is_some(), "{text}");
        }
    }
    // Table keys, clipboard keys and the keys `keys::bind` matches (function
    // keys, Shift with a digit) are not window accelerators.
    for id in [
        "win.remove-selected",
        "win.delete-rows",
        "win.copy",
        "win.paste",
        "win.theme::dark",
        "win.user-guide",
        "win.command-line-options",
        "win.about",
    ] {
        assert!(f.gtk_app.accels_for_action(id).is_empty(), "{id}");
    }
    // The main window carries the capture-phase key controller of `keys`.
    let window: gtk4::Widget = f.app.frame.window.clone().upcast();
    let captures = window
        .observe_controllers()
        .iter::<glib::Object>()
        .filter_map(Result::ok)
        .filter_map(|o| o.downcast::<gtk4::EventControllerKey>().ok())
        .filter(|c| c.propagation_phase() == gtk4::PropagationPhase::Capture)
        .count();
    assert!(captures >= 1);
}

pub fn theme_switches_at_run_time_and_reinks_icons() {
    let f = fixture("theme");
    let settings = gtk4::Settings::default().unwrap();
    WidgetExt::activate_action(&f.app.frame.window, "win.theme", Some(&"dark".to_variant()))
        .unwrap();
    drain();
    assert!(settings.is_gtk_application_prefer_dark_theme());
    assert!(f.app.frame.icons.dark());
    WidgetExt::activate_action(
        &f.app.frame.window,
        "win.theme",
        Some(&"light".to_variant()),
    )
    .unwrap();
    drain();
    assert!(!settings.is_gtk_application_prefer_dark_theme());
    assert!(!f.app.frame.icons.dark());
    let state = f
        .app
        .frame
        .window
        .lookup_action("theme")
        .unwrap()
        .state()
        .unwrap();
    assert_eq!(state.str(), Some("light"));
}

pub fn busy_cursor_follows_the_busy_count_and_rows_render() {
    let held = held_fetch();
    let fetch = held.clone();
    let f = fixture_with("busy", |s| s.fetch = fetch);
    let file = f._dir.path().join("a.txt");
    std::fs::write(&file, b"hello").unwrap();
    let cursor = |app: &App| {
        app.frame
            .window
            .cursor()
            .and_then(|c| c.name())
            .map(|n| n.to_string())
    };
    // A manual update check holds a busy worker until the fetch is released.
    WidgetExt::activate_action(&f.app.frame.window, "win.check-for-updates", None).unwrap();
    drain();
    assert_eq!(cursor(&f.app).as_deref(), Some("progress"));
    assert!(!f.app.w.test.is_sensitive());
    assert!(
        f.app.w.cancel.is_sensitive(),
        "Cancel stays enabled while busy"
    );
    // Cancel drops the check's result, so no dialog opens; the busy count
    // falls when the worker returns.
    f.app.w.cancel.emit_clicked();
    held.release();
    assert!(pump_until(Duration::from_secs(5), || cursor(&f.app).is_none()));
    f.app
        .frame
        .shell
        .with("test-add", |c| c.add_paths(vec![file], None));
    assert!(pump_until(Duration::from_secs(5), || f
        .app
        .w
        .store()
        .n_items()
        == 1));
    assert!(pump_until(Duration::from_secs(5), || cursor(&f.app).is_none()));
    assert_eq!(f.app.frame.status.text(), "Added 1 file");
    // Selecting the row in the view reaches the controller: Details fills.
    f.app.w.selection.select_item(0, true);
    drain();
    assert!(
        f.app.w.details.text().starts_with("a.txt"),
        "{}",
        f.app.w.details.text()
    );
    assert!(f.app.w.remove.is_sensitive());
}

pub fn a_menu_item_run_from_the_bar_returns_the_focus() {
    let f = fixture("bar-focus");
    assert!(menu_item_returns_the_focus(
        &f.app.frame.window,
        &f.app.w.host,
        "win.zoom-reset"
    ));
}

pub fn escape_in_a_search_field_closes_its_window() {
    let f = fixture("search-escape");
    for (action, title) in [
        ("win.command-palette", qconvoy_app::catalog::PALETTE_TITLE),
        (
            "win.keyboard-shortcuts",
            qconvoy_app::catalog::SHORTCUTS_TITLE,
        ),
    ] {
        WidgetExt::activate_action(&f.app.frame.window, action, None).unwrap();
        assert!(pump_until(Duration::from_secs(2), || toplevel(title).is_some()));
        let field = find_search_entry(toplevel(title).unwrap().upcast_ref()).unwrap();
        // The search entry's Escape binding emits stop-search.
        field.emit_by_name::<()>("stop-search", &[]);
        assert!(
            pump_until(Duration::from_secs(2), || toplevel(title).is_none()),
            "{title} stays open"
        );
    }
}

pub fn context_keys_are_bound_and_open_the_menu() {
    let f = fixture("context");
    let table: gtk4::Widget = f.app.w.table.clone().upcast();
    let bound = shortcuts(&table);
    for key in ["<Shift>F10", "Menu", "Delete", "<Shift>Delete", "<Alt>Up"] {
        assert!(
            bound.iter().any(|s| trigger_text(s) == key),
            "table lacks {key}"
        );
    }
    let menu = bound
        .iter()
        .find(|s| trigger_text(s) == "Menu")
        .and_then(|s| s.action())
        .unwrap();
    assert!(!f.app.w.context.is_visible());
    menu.activate(gtk4::ShortcutActionFlags::empty(), &table, None);
    assert!(pump_until(Duration::from_secs(2), || f
        .app
        .w
        .context
        .is_visible()));
    f.app.w.context.popdown();
    for field in [
        f.app.w.host.clone().upcast::<gtk4::Widget>(),
        f.app.w.text.clone().upcast(),
    ] {
        let keys = shortcuts(&field);
        for key in ["<Shift>F10", "Menu"] {
            assert!(
                keys.iter().any(|s| trigger_text(s) == key),
                "field lacks {key}"
            );
        }
    }
    // The field's own menu points at the caret: further right at the end of
    // the text than at its start.
    f.app.w.host.set_text("caret.example.test");
    let text = f.app.w.host.delegate().unwrap().upcast::<gtk4::Widget>();
    let mut xs = Vec::new();
    for at in [0, -1] {
        f.app.w.host.set_position(at);
        settle(&f.app.frame.window);
        qconvoy_gtk::fieldmenu::popup_at_caret(&text);
        let caret = qconvoy_gtk::fieldmenu::caret(&text).unwrap();
        let menu = std::iter::successors(text.first_child(), |w| w.next_sibling())
            .find_map(|w| w.downcast::<gtk4::PopoverMenu>().ok())
            .unwrap();
        assert!(menu.is_visible());
        assert_eq!(menu.pointing_to(), (true, caret));
        xs.push(caret.x());
        menu.popdown();
    }
    assert!(xs[1] > xs[0] + 40, "{xs:?}");
    // Each Tab stop of the empty table carries a name: the scrolled window
    // takes a role GTK 4.14 names.
    assert_eq!(
        f.app.w.table_scroll.accessible_role(),
        gtk4::AccessibleRole::Group
    );
}

pub fn about_opens_with_the_program_icon() {
    let f = fixture("about");
    assert_eq!(f.app.frame.window.icon_name().as_deref(), Some("qconvoy"));
    WidgetExt::activate_action(&f.app.frame.window, "win.about", None).unwrap();
    let about = || {
        gtk4::Window::list_toplevels()
            .into_iter()
            .filter_map(|w| w.downcast::<gtk4::Window>().ok())
            .find(|w| w.title().is_some_and(|t| t.starts_with("QConvoy Send ")))
    };
    assert!(pump_until(Duration::from_secs(2), || about().is_some()));
    let w = about().unwrap();
    assert!(w.is_modal());
    assert_eq!(w.icon_name().as_deref(), Some("qconvoy"));
    let image = find_image(w.upcast_ref(), 48).unwrap();
    // GTK 4.14 stores the SVG resource as a paintable, 4.18 as an icon.
    assert_ne!(image.storage_type(), gtk4::ImageType::Empty);
    w.close();
}

pub fn the_watchdog_starts_after_the_first_frame() {
    let before = Mark::now();
    let f = fixture("watchdog");
    assert!(pump_until(Duration::from_secs(2), || worker_thread_names()
        .contains(&"watchdog".to_string())));
    // The watchdog warns while a probe is late, so a stall of the start is
    // recorded before the case goes on.
    let late = record::since(&before, Kind::Probe);
    assert!(late.is_empty(), "a normal start logged a stall: {late:#?}");
    // A block of the main loop after start still warns. A probe posts up to
    // PROBE_EVERY plus one 50 ms poll after the last one ran, so a shorter
    // block can end before any probe is BUDGET late.
    let block = watchdog::PROBE_EVERY + watchdog::BUDGET + Duration::from_millis(250);
    glib::idle_add_local_once(move || std::thread::sleep(block));
    wait_for(|| {
        holds(
            record::since(&before, Kind::Probe).is_empty(),
            false,
            "no probe warning",
        )
    });
    drop(f);
}

pub fn the_ordered_quit_leaves_no_worker() {
    let f = fixture("quit");
    assert!(pump_until(Duration::from_secs(2), || worker_thread_names()
        .contains(&"watchdog".to_string())));
    f.app.quit();
    assert!(f.app.quitting());
    assert_eq!(f.app.frame.shell.stop(), Stop::Clean);
    assert!(!f.app.frame.window.is_visible());
    assert!(
        pump_until(Duration::from_secs(2), || worker_thread_names().is_empty()),
        "{:?}",
        worker_thread_names()
    );
    // A second quit does nothing.
    f.app.quit();
    assert_eq!(
        lifecycle::exit_code(
            glib::ExitCode::SUCCESS,
            Stop::Running,
            Some(f.app.frame.shell.stop())
        ),
        0
    );
}

pub fn sigterm_closes_the_window_through_the_ordered_quit() {
    let f = fixture("sigterm");
    lifecycle::watch_signals(&f.app.frame.window);
    let status = std::process::Command::new("kill")
        .args(["-TERM", &std::process::id().to_string()])
        .status()
        .unwrap();
    assert!(status.success());
    assert!(pump_until(Duration::from_secs(5), || f.app.quitting()));
    assert_eq!(f.app.frame.shell.stop(), Stop::Clean);
}

/// Queues files named `names` and waits for their rows.
fn add_rows(f: &Fixture, names: &[&str]) {
    let files: Vec<std::path::PathBuf> = names
        .iter()
        .map(|n| {
            let p = f._dir.path().join(n);
            std::fs::write(&p, n.as_bytes()).unwrap();
            p
        })
        .collect();
    let want = f.app.w.store().n_items() + u32::try_from(files.len()).unwrap();
    f.app
        .frame
        .shell
        .with("test-add", |c| c.add_paths(files, None));
    assert!(pump_until(Duration::from_secs(5), || f
        .app
        .w
        .store()
        .n_items()
        == want));
}

fn row_names(f: &Fixture) -> Vec<String> {
    (0..f.app.w.store().n_items())
        .filter_map(|i| f.app.w.store().item(i))
        .map(|o| o.property::<String>("name"))
        .collect()
}

pub fn row_drag_moves_rows_through_the_controller() {
    let f = fixture("drag");
    add_rows(&f, &["a.txt", "b.txt", "c.txt"]);
    let rows = send::drag::RowDrag(vec![0]).to_value();
    assert!(send::drag::drop_value(&f.app, &rows, 3));
    drain();
    assert_eq!(row_names(&f), ["b.txt", "c.txt", "a.txt"]);
    assert_eq!(f.app.frame.status.text(), "Moved to 3 of 3");
    assert_eq!(f.app.w.selected(), [2], "the moved row stays selected");
    // The drop position: the upper half of a row drops before it, the
    // lower half after it, below every row at the end.
    settle(&f.app.frame.window);
    let scroll: &gtk4::Widget = f.app.w.table_scroll.upcast_ref();
    let cell = find_label(f.app.w.table.upcast_ref(), "c.txt").unwrap();
    let b = cell.compute_bounds(scroll).unwrap();
    let (top, bottom) = (f64::from(b.y()), f64::from(b.y() + b.height()));
    assert_eq!(send::drag::drop_index(&f.app, top + 1.0).0, 1);
    assert_eq!(send::drag::drop_index(&f.app, bottom - 1.0).0, 2);
    // The row padding above and below the cell belongs to the row, not to
    // the end of the table.
    let a = find_label(f.app.w.table.upcast_ref(), "a.txt").unwrap();
    let below = a.compute_bounds(scroll).unwrap();
    assert!(f64::from(below.y()) > bottom + 2.0, "rows are padded");
    assert_eq!(send::drag::drop_index(&f.app, top - 1.0).0, 1);
    assert_eq!(send::drag::drop_index(&f.app, bottom + 1.0).0, 2);
    assert_eq!(send::drag::drop_index(&f.app, 10_000.0), (3, None));
    // Files dropped from outside queue at the drop position.
    let d = f._dir.path().join("d.txt");
    std::fs::write(&d, b"d").unwrap();
    let files = gtk4::gdk::FileList::from_array(&[gio::File::for_path(&d)]).to_value();
    assert!(send::drag::drop_value(&f.app, &files, 1));
    assert!(pump_until(Duration::from_secs(5), || f
        .app
        .w
        .store()
        .n_items()
        == 4));
    assert_eq!(row_names(&f), ["b.txt", "d.txt", "c.txt", "a.txt"]);
    // Any other value is refused.
    assert!(!send::drag::drop_value(&f.app, &"text".to_value(), 0));
}

pub fn a_row_reads_as_file_state_and_progress() {
    let f = fixture("row-name");
    add_rows(&f, &["a.txt", "b.txt"]);
    let row = RowView {
        name: "a.txt".into(),
        size: 200,
        status: "Sending".into(),
        progress: Some((90, 200)),
    };
    f.app
        .frame
        .shell
        .with("test-progress", |c| c.view_mut().set_row(0, &row));
    settle(&f.app.frame.window);
    let mut all = Vec::new();
    descendants(f.app.w.table.upcast_ref(), &mut all);
    let named = all
        .iter()
        .filter(|w| w.accessible_role() == gtk4::AccessibleRole::Row)
        .filter(|w| gtk4::test_accessible_has_property(*w, gtk4::AccessibleProperty::Label))
        .count();
    assert_eq!(named, 2, "every row carries its accessible name");
    let bar = all
        .iter()
        .find_map(|w| {
            w.downcast_ref::<gtk4::ProgressBar>()
                .filter(|b| b.is_visible())
                .cloned()
        })
        .expect("the sending row's bar");
    assert!((bar.fraction() - 0.45).abs() < 1e-9);
    for p in [
        gtk4::AccessibleProperty::ValueMin,
        gtk4::AccessibleProperty::ValueMax,
        gtk4::AccessibleProperty::ValueNow,
        gtk4::AccessibleProperty::ValueText,
    ] {
        assert!(gtk4::test_accessible_has_property(&bar, p), "{p:?}");
    }
}

pub fn a_keyboard_move_announces_the_new_position() {
    let f = fixture("move");
    add_rows(&f, &["a.txt", "b.txt", "c.txt"]);
    f.app.w.selection.select_item(0, true);
    drain();
    WidgetExt::activate_action(&f.app.frame.window, "win.move-down", None).unwrap();
    drain();
    assert_eq!(row_names(&f), ["b.txt", "a.txt", "c.txt"]);
    assert_eq!(f.app.frame.status.text(), "Moved to 2 of 3");
    // GTK 4.14 exposes a Status-role label with an empty AT-SPI name.
    assert_eq!(
        f.app.frame.status.accessible_role(),
        gtk4::AccessibleRole::Label
    );
}

pub fn the_table_menu_opens_below_the_focused_row() {
    let f = fixture("focus-menu");
    add_rows(&f, &["a.txt", "b.txt"]);
    let table = &f.app.w.table;
    table.grab_focus();
    table.scroll_to(1, None, gtk4::ListScrollFlags::FOCUS, None);
    settle(&f.app.frame.window);
    let (x, y) = qconvoy_gtk::table::focus_point(&f.app.frame.window, table);
    let cell = find_label(table.upcast_ref(), "b.txt").unwrap();
    let b = cell.compute_bounds(table).unwrap();
    assert_eq!(x, f64::from(b.x()), "the row's text edge");
    assert!(
        y >= f64::from(b.y() + b.height()) - 1.0,
        "below the row: {y}"
    );
    press(table, "<Shift>F10");
    assert!(pump_until(Duration::from_secs(2), || f
        .app
        .w
        .context
        .is_visible()));
    let (_, at) = f.app.w.context.pointing_to();
    #[allow(clippy::cast_possible_truncation)]
    let want = (x as i32, y as i32);
    assert_eq!((at.x(), at.y()), want);
    f.app.w.context.popdown();
}

pub fn lists_at_the_profile_cap_open_within_the_task_bound() {
    for count in [0, qconvoy_app::profiles::MAX_PROFILES] {
        lists_open_within_the_bound(count);
    }
}

fn lists_open_within_the_bound(count: usize) {
    let f = fixture_with("profiles", |s| {
        for n in 0..count {
            let id = qconvoy_app::profiles::ProfileId::fresh().unwrap();
            s.profiles
                .add(id, &format!("profile {n:03}"), SendFields::default())
                .unwrap();
        }
    });
    drain();
    assert_eq!(
        f.app.frame.profile_names.n_items(),
        u32::try_from(count.max(1)).unwrap()
    );
    let t = std::time::Instant::now();
    f.app.frame.profiles.emit_by_name::<()>("activate", &[]);
    let switcher = t.elapsed().max(slowest_turn(Duration::from_millis(300)));
    let t = std::time::Instant::now();
    WidgetExt::activate_action(&f.app.frame.window, "win.command-palette", None).unwrap();
    let palette = t.elapsed().max(slowest_turn(Duration::from_millis(300)));
    let w = toplevel(qconvoy_app::catalog::PALETTE_TITLE).unwrap();
    let field = find_search_entry(w.upcast_ref()).unwrap();
    let every = list_rows(w.upcast_ref());
    let t = std::time::Instant::now();
    field.set_text("cfu");
    let filter = t.elapsed().max(slowest_turn(Duration::from_millis(400)));
    println!(
        "gui: {count} profiles, longest turn: switcher open {switcher:?}, palette open \
         {palette:?}, palette filter {filter:?}"
    );
    if !cfg!(debug_assertions) {
        for (what, took) in [
            ("switcher", switcher),
            ("palette", palette),
            ("filter", filter),
        ] {
            assert!(took < TASK_BOUND, "{what} took {took:?}");
        }
    }
    // A bind sets no tooltip (two thirds of an X11 fill when it did): each
    // row and its keys label query theirs on hover.
    field.set_text("");
    wait_for(|| {
        let shown = list_rows(w.upcast_ref());
        holds(
            shown == every,
            true,
            &format!("{shown} of {every} entries shown"),
        )
    });
    settle(&w);
    let mut all = Vec::new();
    descendants(w.upcast_ref(), &mut all);
    let list = all
        .iter()
        .find_map(|w| w.downcast_ref::<gtk4::ListView>().cloned())
        .unwrap();
    let entries = list.model().unwrap().n_items();
    let mut rows = Vec::new();
    descendants(list.upcast_ref(), &mut rows);
    let lines: Vec<&gtk4::Widget> = rows.iter().filter(|w| w.is::<gtk4::Box>()).collect();
    assert!(!lines.is_empty());
    assert!(u32::try_from(lines.len()).unwrap() <= entries);
    for line in lines {
        assert!(line.has_tooltip() && line.tooltip_text().is_none());
        let keys = line.last_child().unwrap();
        assert!(keys.has_tooltip() && keys.tooltip_text().is_none());
    }
    w.close();
}
