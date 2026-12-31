//! The Receive window's Allow from row: typed text reaches the controller,
//! an entry that does not parse shows its error beside the field and
//! disables Receive, and the row is saved and restored with the fields.
//! Every placeholder of both programs, the error texts, the dim labels and the About link
//! read at 4.5:1 or more in Light and Dark, and a placeholder wider than its field
//! ends in an ellipsis.

use gtk4::prelude::*;
use gtk4::{gdk, graphene};
use qconvoy_app::catalog;
use qconvoy_app::enablement::Reason;
use qconvoy_app::keymap::{KeyForm, Program};
use qconvoy_app::labels::{self, Control};
use qconvoy_app::receive::{MAX_LOG, ReceiveControl};

use super::harness::*;
use super::receive_cases::{fixture, key_file};

pub fn the_allow_row_shows_an_entry_error_and_disables_receive() {
    let f = fixture("recv-allow");
    let w = &f.app.w;
    assert_eq!(
        w.allow.placeholder_text().as_deref(),
        Some(catalog::ALLOW_ANY)
    );
    assert!(!w.allow_error.is_visible());
    let landing = f.dir.path().join("in");
    let key = key_file(f.dir.path());
    f.app.frame.shell.with("test-fields", |c| {
        c.set_landing(Some(landing.clone()));
        c.set_key_file(Some(key.clone()));
    });
    wait_until("Receive enabled", || w.receive.is_sensitive());
    let top = &f.app.frame.window;
    let x = |widget: &gtk4::Widget| widget.compute_bounds(top).unwrap().x();
    let edge = |widget: &gtk4::Widget| {
        let r = widget.compute_bounds(top).unwrap();
        r.x() + r.width()
    };
    let field_edge = edge(w.allow.upcast_ref());
    w.allow.set_text("192.0.2.0/24, 192.0.2.300");
    settle(top);
    assert!(w.allow_error.is_visible());
    // The error starts the Browse column and leaves the field column as it was.
    assert!((x(w.allow_error.upcast_ref()) - x(w.browse_landing.upcast_ref())).abs() < 1.0);
    assert!((edge(w.allow.upcast_ref()) - field_edge).abs() < 1.0);
    let shown = "Not an IP address or prefix: 192.0.2.300";
    assert_eq!(w.allow_error.text(), shown);
    assert_eq!(tooltip(&w.allow_error), shown);
    assert!(w.allow.has_css_class("error"));
    assert!(!w.receive.is_sensitive());
    let reason = labels::tooltip(
        Program::Receive,
        Control::Receive(ReceiveControl::Receive),
        KeyForm::Gtk,
        Err(Reason::AllowInvalid),
    );
    assert_eq!(tooltip(&w.receive), reason);
    w.allow.set_text("192.0.2.0/24, 2001:db8::/32");
    drain();
    assert!(!w.allow_error.is_visible());
    assert!(!w.allow.has_css_class("error"));
    assert!(w.receive.is_sensitive());
}

/// WCAG relative luminance of 8-bit `r`, `g`, `b`.
fn relative_luminance([r, g, b]: [u8; 3]) -> f64 {
    let channel = |v: u8| {
        let c = f64::from(v) / 255.0;
        if c <= 0.039_28 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
}

/// The contrast of `entry`'s text as `window` draws it now: the
/// most common pixel inside the entry is the field, and the pixel farthest
/// from it in luminance is the text's color.
fn text_contrast(window: &gtk4::Window, entry: &gtk4::Widget) -> f64 {
    settle(window);
    let (width, height) = (window.width(), window.height());
    let snap = gtk4::Snapshot::new();
    gtk4::WidgetPaintable::new(Some(window)).snapshot(&snap, f64::from(width), f64::from(height));
    let node = snap.to_node().expect("a painted window draws");
    let renderer = window.native().and_then(|n| n.renderer()).unwrap();
    #[allow(clippy::cast_precision_loss)]
    let area = graphene::Rect::new(0.0, 0.0, width as f32, height as f32);
    let texture: gdk::Texture = renderer.render_texture(&node, Some(&area));
    let (tw, th) = (texture.width() as usize, texture.height() as usize);
    let mut bits = vec![0u8; tw * th * 4];
    texture.download(&mut bits, tw * 4);
    let r = entry.compute_bounds(window).unwrap();
    // Inside the frame: 4 px in from each edge.
    let (x0, y0) = (r.x() as usize + 4, r.y() as usize + 4);
    let (x1, y1) = (
        (r.x() + r.width()) as usize - 4,
        (r.y() + r.height()) as usize - 4,
    );
    let mut pixels = Vec::new();
    for y in y0..y1.min(th) {
        for x in x0..x1.min(tw) {
            // GDK_MEMORY_DEFAULT: B, G, R, A in memory; the window is opaque.
            let i = (y * tw + x) * 4;
            pixels.push([bits[i + 2], bits[i + 1], bits[i]]);
        }
    }
    let mut counts = std::collections::HashMap::new();
    for p in &pixels {
        *counts.entry(*p).or_insert(0usize) += 1;
    }
    let field = counts.into_iter().max_by_key(|(_, n)| *n).unwrap().0;
    let lf = relative_luminance(field);
    pixels
        .iter()
        .map(|p| {
            let lp = relative_luminance(*p);
            (lp.max(lf) + 0.05) / (lp.min(lf) + 0.05)
        })
        .fold(1.0, f64::max)
}

/// Asserts each empty entry of `window` showing a placeholder reads at
/// 4.5:1 and returns the placeholders read.
fn assert_placeholders(window: &gtk4::Window, what: &str) -> Vec<String> {
    let mut all = Vec::new();
    descendants(window.upcast_ref(), &mut all);
    let mut read = Vec::new();
    for w in all {
        let Ok(entry) = w.clone().downcast::<gtk4::Entry>() else {
            continue;
        };
        let Some(shown) = entry.placeholder_text() else {
            continue;
        };
        if !entry.text().is_empty() || !entry.is_drawable() {
            continue;
        }
        let ratio = text_contrast(window, &w);
        println!("  {what} placeholder {shown:?}: {ratio:.2}:1");
        assert!(
            ratio >= 4.5,
            "{what} placeholder {shown:?} reads {ratio:.2}:1"
        );
        read.push(shown.to_string());
    }
    read
}

pub fn every_placeholder_reads_at_4_5_to_1_in_both_themes() {
    for theme in ["light", "dark"] {
        let f = fixture("recv-cue");
        let window = &f.app.frame.window;
        WidgetExt::activate_action(window, "win.theme", Some(&theme.to_variant())).unwrap();
        let landing = f.dir.path().join("in");
        f.app
            .frame
            .shell
            .with("test-fields", |c| c.set_landing(Some(landing.clone())));
        let read = assert_placeholders(window.upcast_ref(), &format!("Receive {theme}"));
        assert!(
            read.iter().any(|c| c == catalog::ALLOW_ANY),
            "{theme}: Allow from read"
        );
        let s = super::send_cases::fixture("send-cue");
        WidgetExt::activate_action(&s.app.frame.window, "win.theme", Some(&theme.to_variant()))
            .unwrap();
        assert_placeholders(s.app.frame.window.upcast_ref(), &format!("Send {theme}"));
        // The theme is display-wide: leave Light for the cases after this.
        WidgetExt::activate_action(
            &s.app.frame.window,
            "win.theme",
            Some(&"light".to_variant()),
        )
        .unwrap();
    }
}

pub fn a_long_staging_placeholder_ends_in_an_ellipsis() {
    for theme in ["light", "dark"] {
        let f = fixture("recv-cueclip");
        let window = &f.app.frame.window;
        WidgetExt::activate_action(window, "win.theme", Some(&theme.to_variant())).unwrap();
        let landing = f.dir.path().join("x".repeat(200));
        f.app
            .frame
            .shell
            .with("test-fields", |c| c.set_landing(Some(landing.clone())));
        settle(window);
        let staging = &f.app.w.staging;
        let shown = staging.placeholder_text().expect("a staging placeholder");
        let mut all = Vec::new();
        descendants(staging.upcast_ref(), &mut all);
        let label = all
            .into_iter()
            .filter_map(|w| w.downcast::<gtk4::Label>().ok())
            .find(|l| l.label() == shown)
            .expect("the placeholder label");
        assert!(
            label.layout().is_ellipsized(),
            "{theme}: {shown:?} is not ellipsized"
        );
        WidgetExt::activate_action(window, "win.theme", Some(&"light".to_variant())).unwrap();
    }
}

/// The labels of `window`.
fn labels_in(window: &gtk4::Window) -> Vec<gtk4::Label> {
    let mut all = Vec::new();
    descendants(window.upcast_ref(), &mut all);
    all.into_iter()
        .filter_map(|w| w.downcast::<gtk4::Label>().ok())
        .collect()
}

/// The column header `label` is in.
fn header_button(label: &gtk4::Label) -> Option<gtk4::Widget> {
    let mut at = label.parent();
    while let Some(w) = at {
        at = w.parent();
        if w.css_name() == "button" && at.as_ref().is_some_and(|p| p.css_name() == "header") {
            return Some(w);
        }
    }
    None
}

/// The column titles `window` shows.
fn column_titles(window: &gtk4::Window) -> Vec<gtk4::Label> {
    settle(window);
    labels_in(window)
        .into_iter()
        .filter(|l| l.is_drawable() && !l.text().is_empty() && header_button(l).is_some())
        .collect()
}

/// The dialog open over `window`.
fn dialog_of(window: &gtk4::Window) -> gtk4::Window {
    gtk4::Window::list_toplevels()
        .into_iter()
        .filter_map(|w| w.downcast::<gtk4::Window>().ok())
        .find(|w| w.is_visible() && w.transient_for().as_ref() == Some(window))
        .expect("a dialog opens")
}

/// Dim labels with what they show, and the name and group of the selected row.
type PaletteLabels = ([(&'static str, gtk4::Label); 2], [gtk4::Label; 2]);

/// Filters `palette` to the profile commands and returns the group label of an
/// enabled row and the name of a disabled one, both off the selected row, then
/// the name and the group label of the selected row.
fn palette_labels(palette: &gtk4::Window) -> PaletteLabels {
    let mut all = Vec::new();
    descendants(palette.upcast_ref(), &mut all);
    let field = all
        .into_iter()
        .find_map(|w| w.downcast::<gtk4::SearchEntry>().ok())
        .expect("the filter");
    field.set_text("Profile");
    // The name in the first shown row that is `disabled` and `selected` as asked.
    let row = |disabled: bool, selected: bool| {
        labels_in(palette)
            .into_iter()
            .filter(|l| l.is_mapped() && l.prev_sibling().is_none())
            .find(|l| {
                let Some(line) = l.parent() else { return false };
                line.has_css_class("dim-label") == disabled
                    && line.parent().is_some_and(|r| {
                        r.css_name() == "row"
                            && r.state_flags().contains(gtk4::StateFlags::SELECTED) == selected
                    })
            })
    };
    wait_until("a disabled palette row", || row(true, false).is_some());
    let name = |disabled, selected| row(disabled, selected).expect("a palette row");
    let group = |name: &gtk4::Label| {
        let next = name.next_sibling().and_downcast::<gtk4::Label>();
        next.expect("a group label")
    };
    let selected = name(false, true);
    let dim = [
        ("group", group(&name(false, false))),
        ("disabled row", name(true, false)),
    ];
    let marked = group(&selected);
    (dim, [selected, marked])
}

/// The least ratio of ordinary text's contrast to a hint's.
const WEAKER: f64 = 1.5;

/// The error label, the entry in error, the dim labels, the column headers and
/// the About link, drawn as full blocks, whose pixels are the ink without a
/// glyph's anti-aliasing. The same windows throughout, so each follows the
/// switch.
pub fn colored_texts_read_at_4_5_to_1_across_a_theme_switch() {
    let f = fixture("recv-ink");
    let w = &f.app.w;
    let window: &gtk4::Window = f.app.frame.window.upcast_ref();
    // Spaces, so a label as wide as its text shows the background too.
    let blocks = "\u{2588}".repeat(4) + "        ";
    w.allow.set_text(&blocks);
    settle(window);
    assert!(w.allow_error.is_visible());
    w.allow_error.set_text(&blocks);
    let reads = |top: &gtk4::Window, what: &str, widget: &gtk4::Widget| {
        let ratio = text_contrast(top, widget);
        println!("  {what}: {ratio:.2}:1");
        assert!(ratio >= 4.5, "{what} reads {ratio:.2}:1");
        ratio
    };
    let s = super::send_cases::fixture("send-ink");
    let send: &gtk4::Window = s.app.frame.window.upcast_ref();
    let hints = [
        (window, catalog::received_cap(MAX_LOG)),
        (window, catalog::NO_OPEN_HINT.to_string()),
        (send, catalog::DROP_HINT.to_string()),
    ]
    .map(|(top, text)| {
        settle(top);
        let label = labels_in(top)
            .into_iter()
            .find(|l| l.text() == text)
            .expect("a hint label");
        label.set_text(&blocks);
        (top, label, text)
    });
    let titles = [window, send].map(|top| {
        let shown = column_titles(top);
        assert!(!shown.is_empty(), "a table without column headers");
        for title in &shown {
            title.set_text(&blocks);
        }
        (top, shown)
    });
    f.app.frame.status.set_text(&blocks);
    for theme in ["light", "dark", "light"] {
        // Each program window styles the whole display; a program has one.
        for top in [window, send] {
            WidgetExt::activate_action(top, "win.theme", Some(&theme.to_variant())).unwrap();
        }
        reads(
            window,
            &format!("{theme} error"),
            w.allow_error.upcast_ref(),
        );
        reads(
            window,
            &format!("{theme} entry in error"),
            w.allow.upcast_ref(),
        );
        let status = &f.app.frame.status;
        let plain = reads(window, &format!("{theme} status"), status.upcast_ref());
        for (top, label, text) in &hints {
            let hint = reads(top, &format!("{theme} {text:?}"), label.upcast_ref());
            assert!(
                plain / hint >= WEAKER,
                "{theme} {text:?} is as strong as text"
            );
        }
        for (top, shown) in &titles {
            for (i, title) in shown.iter().enumerate() {
                let what = format!("{theme} {:?} column {i}", top.title().unwrap_or_default());
                let rest = reads(top, &what, title.upcast_ref());
                assert!(plain / rest >= WEAKER, "{what} is as strong as text");
                let header = header_button(title).expect("a column header");
                for state in [gtk4::StateFlags::PRELIGHT, gtk4::StateFlags::ACTIVE] {
                    header.set_state_flags(state, false);
                    let marked = reads(top, &format!("{what} {state:?}"), title.upcast_ref());
                    header.unset_state_flags(state);
                    assert!(
                        marked / rest >= WEAKER,
                        "{what}: {state:?} looks as at rest"
                    );
                }
            }
        }
        WidgetExt::activate_action(window, "win.command-palette", None).unwrap();
        let palette = dialog_of(window);
        settle(&palette);
        let (dim, selected) = palette_labels(&palette);
        for (what, label) in dim {
            label.set_text(&blocks);
            reads(
                &palette,
                &format!("{theme} palette {what}"),
                label.upcast_ref(),
            );
        }
        // The desktop theme colors a selected row: its group reads as its name.
        let [name, group] = selected.map(|label| {
            label.set_text(&blocks);
            text_contrast(&palette, label.upcast_ref())
        });
        println!("  {theme} palette selected row: name {name:.2}:1, group {group:.2}:1");
        assert!((name - group).abs() < 0.1, "{theme}: {name:.2}, {group:.2}");
        palette.close();
        drain();
        WidgetExt::activate_action(window, "win.about", None).unwrap();
        let about = dialog_of(window);
        let mut all = Vec::new();
        descendants(about.upcast_ref(), &mut all);
        let fact = labels_in(&about)
            .into_iter()
            .find(|l| l.has_css_class("caption"))
            .expect("a runtime fact");
        fact.set_text(&blocks);
        reads(&about, &format!("{theme} About fact"), fact.upcast_ref());
        let link = all
            .into_iter()
            .find_map(|w| w.downcast::<gtk4::LinkButton>().ok())
            .expect("the project link");
        link.set_label(&blocks);
        reads(&about, &format!("{theme} link"), link.upcast_ref());
        about.close();
        drain();
    }
}
