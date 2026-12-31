use std::sync::atomic::Ordering;

use super::tests::rig;
use super::*;
use crate::enablement::Reason;

#[test]
fn an_invalid_allow_entry_shows_its_error_and_disables_receive() {
    let mut r = rig();
    assert_eq!(r.c.view().allow_errors, [None]);
    assert_eq!(r.state(ReceiveControl::AllowField), Ok(()));
    r.c.set_allow("192.0.2.0/24, 192.0.2.300");
    assert_eq!(r.state(ReceiveControl::Receive), Err(Reason::AllowInvalid));
    let shown = "Not an IP address or prefix: 192.0.2.300";
    assert_eq!(r.c.view().allow_errors.last(), Some(&Some(shown.into())));
    r.c.set_allow("192.0.2.0/24, 192.0.2.30");
    r.c.set_allow("192.0.2.0/24, 192.0.2.3");
    assert_eq!(r.c.view().allow_errors, [None, Some(shown.into()), None]);
    r.c.set_allow("2001:db8::/129");
    assert_eq!(
        r.c.view().allow_errors.last(),
        Some(&Some("Prefix length over 128: 2001:db8::/129".into()))
    );
    r.c.set_allow("192.0.2.77/24");
    assert_eq!(
        r.c.view().allow_errors.last(),
        Some(&Some("Use 192.0.2.0/24 instead of 192.0.2.77/24".into()))
    );
    r.c.set_allow("");
    assert_eq!(r.state(ReceiveControl::Receive), Ok(()));
}

#[test]
fn receive_starts_with_the_allow_list_and_locks_the_field() {
    let mut r = rig();
    r.c.set_allow("192.0.2.0/24 2001:db8::1");
    r.c.command(CommandId::Receive);
    r.settle();
    assert!(r.c.receiving());
    assert_eq!(r.engine.starts.load(Ordering::SeqCst), 1);
    assert_eq!(*r.engine.allow.lock().unwrap(), "192.0.2.0/24, 2001:db8::1");
    assert_eq!(r.state(ReceiveControl::AllowField), Err(Reason::Receiving));
    r.c.command(CommandId::Stop);
    r.settle();
    assert_eq!(r.state(ReceiveControl::AllowField), Ok(()));
}
