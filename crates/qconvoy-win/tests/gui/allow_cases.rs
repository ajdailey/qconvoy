//! The Receive window's Allow from row: typed text reaches the controller,
//! an entry that does not parse shows its error at the start of the button
//! column and disables Receive.

use std::time::Duration;

use qconvoy_app::catalog;
use qconvoy_app::enablement::Reason;

use super::harness::*;
use super::layout_cases::rect;

pub const CASES: [(&str, fn()); 1] = [(
    "the_allow_row_shows_an_entry_error_and_disables_receive",
    the_allow_row_shows_an_entry_error_and_disables_receive,
)];

fn the_allow_row_shows_an_entry_error_and_disables_receive() {
    let f = fixture("allow");
    let (w, frame) = (&f.app.w, &f.app.frame);
    let win = frame.window;
    w.port.set_text(&free_port().to_string());
    let landing = f.dir.path().join("in");
    std::fs::create_dir_all(&landing).unwrap();
    let key = key_file(f.dir.path());
    frame.shell.with("test-fields", |c| {
        c.set_landing(Some(landing.clone()));
        c.set_key_file(Some(key.clone()));
    });
    assert!(pump_until(Duration::from_secs(5), || w.receive.enabled()));
    assert_eq!(w.allow_error.text(), "");
    w.allow.set_text("192.0.2.0/24, 192.0.2.300");
    assert!(pump_until(Duration::from_secs(2), || !w.receive.enabled()));
    let shown = "Not an IP address or prefix: 192.0.2.300";
    assert_eq!(w.allow_error.text(), shown);
    assert_eq!(frame.tips.text(w.allow_error), shown);
    assert_eq!(
        frame.tips.text(w.receive),
        catalog::reason(Reason::AllowInvalid)
    );
    assert_eq!(
        rect(win, w.allow_error).x,
        rect(win, w.browse_landing).x,
        "the error starts the Browse column"
    );
    assert_eq!(
        rect(win, w.allow).x + rect(win, w.allow).w,
        rect(win, w.key).x + rect(win, w.key).w,
        "the Allow from field ends the field column"
    );
    w.allow.set_text("192.0.2.0/24, 2001:db8::/32");
    assert!(pump_until(Duration::from_secs(2), || w.receive.enabled()));
    assert_eq!(w.allow_error.text(), "");
}
