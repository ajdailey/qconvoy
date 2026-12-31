//! The Receive window's Allow from row: typed text reaches the controller,
//! an entry that does not parse shows its error in the button column and
//! disables Receive.

use std::time::Duration;

use objc2_foundation::NSString;
use qconvoy_app::catalog;
use qconvoy_app::enablement::Reason;
use qconvoy_app::keymap::{KeyForm, Program};
use qconvoy_app::labels::{self, Control};
use qconvoy_app::receive::ReceiveControl;
use qconvoy_mac::sys;

use super::harness::*;

pub fn the_allow_row_shows_an_entry_error_and_disables_receive() {
    let f = fixture("recv-allow");
    let (w, window) = (&f.app.w, &f.app.frame.window);
    assert_eq!(
        sys::placeholder::text(&w.allow),
        Some(catalog::ALLOW_ANY.to_string())
    );
    assert!(w.allow_error.isHidden());
    let landing = f.dir.path().join("in");
    let key = key_file(f.dir.path());
    f.app.frame.shell.with("test-fields", |c| {
        c.set_landing(Some(landing.clone()));
        c.set_key_file(Some(key.clone()));
    });
    assert!(pump_until(Duration::from_secs(5), || w.receive.isEnabled()));
    assert!(sys::type_text(
        window,
        &w.allow,
        "192.0.2.0/24, 192.0.2.300"
    ));
    wait_for(|| holds(w.allow_error.isHidden(), false, "the entry error hidden"));
    let shown = "Not an IP address or prefix: 192.0.2.300";
    assert_eq!(text(&w.allow_error), shown);
    assert_eq!(tooltip(&w.allow_error), shown);
    assert!(!w.receive.isEnabled());
    let reason = labels::tooltip(
        Program::Receive,
        Control::Receive(ReceiveControl::Receive),
        KeyForm::Mac,
        Err(Reason::AllowInvalid),
    );
    assert_eq!(tooltip(&w.receive), reason);
    w.allow.setStringValue(&NSString::from_str(""));
    assert!(sys::type_text(window, &w.allow, "2001:db8::/32"));
    wait_for(|| holds(w.allow_error.isHidden(), true, "the entry error hidden"));
    wait_for(|| holds(w.receive.isEnabled(), true, "Receive enabled"));
}
