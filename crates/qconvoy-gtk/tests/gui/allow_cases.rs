//! The Receive window's Allow from row: typed text reaches the controller,
//! an entry that does not parse shows its error beside the field and
//! disables Receive, and the row is saved and restored with the fields.

use std::time::Duration;

use gtk4::prelude::*;
use qconvoy_app::catalog;
use qconvoy_app::enablement::Reason;
use qconvoy_app::keymap::{KeyForm, Program};
use qconvoy_app::labels::{self, Control};
use qconvoy_app::receive::ReceiveControl;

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
    assert!(pump_until(Duration::from_secs(5), || w
        .receive
        .is_sensitive()));
    let top = &f.app.frame.window;
    let x = |widget: &gtk4::Widget| widget.compute_bounds(top).unwrap().x();
    let edge = |widget: &gtk4::Widget| {
        let r = widget.compute_bounds(top).unwrap();
        r.x() + r.width()
    };
    let field_edge = edge(w.allow.upcast_ref());
    w.allow.set_text("192.0.2.0/24, 192.0.2.300");
    pump(Duration::from_millis(200));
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
    pump(Duration::from_millis(20));
    assert!(!w.allow_error.is_visible());
    assert!(!w.allow.has_css_class("error"));
    assert!(w.receive.is_sensitive());
}
