//! Sender and receiver sessions driven against each other in memory,
//! covering the preamble and handshake rows of the receiver state table.

use crate::framing::{Header, header};
use crate::key::Psk;
use crate::preamble::{Preamble, SUPPORTED, VersionRange};
use crate::reason::{Reason, ReasonCode};
use crate::receiver::{Action, ReceiverConfig, ReceiverOutput, ReceiverSession, ReceiverState};
use crate::sender::{SenderAction, SenderOutput, SenderSession, SenderState, SessionEnd};

const CONFIG: ReceiverConfig = ReceiverConfig {
    max_file_size: 0,
    resume_retention_secs: 86_400,
};

enum Wire {
    Refusal(u8),
    Message(Vec<u8>),
}

fn split(bytes: &[u8]) -> Wire {
    match header([bytes[0], bytes[1]]) {
        Header::Refusal => Wire::Refusal(bytes[2]),
        Header::Message(len) => {
            assert_eq!(bytes.len(), len + 2);
            Wire::Message(bytes[2..].to_vec())
        }
    }
}

fn l_wire(out: &[ReceiverOutput]) -> Vec<Vec<u8>> {
    out.iter()
        .filter_map(|o| match o {
            ReceiverOutput::Wire(w) => Some(w.clone()),
            _ => None,
        })
        .collect()
}

fn s_wire(out: &[SenderOutput]) -> Vec<Vec<u8>> {
    out.iter()
        .filter_map(|o| match o {
            SenderOutput::Wire(w) => Some(w.clone()),
            _ => None,
        })
        .collect()
}

fn to_receiver(l: &mut ReceiverSession, wire: &[u8]) -> Vec<ReceiverOutput> {
    match split(wire) {
        Wire::Refusal(r) => l.on_refusal(r),
        Wire::Message(m) => l.on_message(&m),
    }
}

fn to_sender(s: &mut SenderSession, wire: &[u8]) -> Vec<SenderOutput> {
    match split(wire) {
        Wire::Refusal(r) => s.on_refusal(r),
        Wire::Message(m) => s.on_message(&m),
    }
}

fn preambles(s_psk: Psk, l_psk: Psk) -> (SenderSession, ReceiverSession, Vec<u8>) {
    let (mut s, s_pre) = SenderSession::new(s_psk, SUPPORTED);
    let mut l = ReceiverSession::new(l_psk, SUPPORTED, CONFIG);
    assert_eq!(l.state(), ReceiverState::Preamble);
    let out = l.on_preamble(&s_pre);
    assert_eq!(l.state(), ReceiverState::Handshake);
    let l_pre: Preamble = l_wire(&out)[0].as_slice().try_into().unwrap();
    let m1 = s_wire(&s.on_preamble(&l_pre)).remove(0);
    assert_eq!(s.state(), SenderState::Handshake);
    (s, l, m1)
}

/// Runs the handshake to the point where the receiver has read message 3.
fn handshake(s_psk: Psk, l_psk: Psk) -> (SenderSession, ReceiverSession, Vec<ReceiverOutput>) {
    let (mut s, mut l, m1) = preambles(s_psk, l_psk);
    let m2 = l_wire(&to_receiver(&mut l, &m1)).remove(0);
    let m3 = s_wire(&to_sender(&mut s, &m2)).remove(0);
    assert_eq!(s.state(), SenderState::AwaitingWelcome);
    let out = to_receiver(&mut l, &m3);
    (s, l, out)
}

fn psk(b: u8) -> Psk {
    Psk::from_bytes([b; 32])
}

fn close() -> ReceiverOutput {
    ReceiverOutput::Act(Action::Close)
}

#[test]
fn a_session_opens_and_closes() {
    let (mut s, mut l, out) = handshake(psk(1), psk(1));
    assert_eq!(out, [ReceiverOutput::Authenticated]);
    let welcome = l_wire(&l.admit(true)).remove(0);
    assert_eq!(l.state(), ReceiverState::Idle);
    let out = to_sender(&mut s, &welcome);
    assert!(matches!(
        &out[..],
        [SenderOutput::Act(SenderAction::Welcomed(_))]
    ));
    assert_eq!(s.state(), SenderState::Idle);
    let close_frame = s.close().unwrap();
    assert_eq!(to_receiver(&mut l, &close_frame), [close()]);
    assert_eq!(l.state(), ReceiverState::Closed);
}

#[test]
fn no_session_slot_is_too_many_sessions() {
    let (mut s, mut l, _) = handshake(psk(1), psk(1));
    let out = l.admit(false);
    assert_eq!(out.last(), Some(&close()));
    let error = l_wire(&out).remove(0);
    let ended = to_sender(&mut s, &error);
    let code = ReasonCode::from(Reason::TooManySessions);
    assert_eq!(
        ended,
        [SenderOutput::Act(SenderAction::Ended(SessionEnd::Refused(
            code
        )))]
    );
}

#[test]
fn a_wrong_psk_is_auth_failed_in_cleartext() {
    let (mut s, _, out) = handshake(psk(1), psk(2));
    let refusal = l_wire(&out).remove(0);
    assert_eq!(refusal, [0, 0, 0x02]);
    assert_eq!(out.last(), Some(&close()));
    let code = ReasonCode::from(Reason::AuthFailed);
    assert_eq!(
        to_sender(&mut s, &refusal),
        [SenderOutput::Act(SenderAction::Ended(SessionEnd::Refused(
            code
        )))]
    );
}

#[test]
fn a_welcome_that_fails_to_decrypt_is_auth_failed() {
    let (mut s, mut l, _) = handshake(psk(1), psk(1));
    let mut welcome = l_wire(&l.admit(true)).remove(0);
    welcome[5] ^= 1;
    assert_eq!(
        to_sender(&mut s, &welcome),
        [SenderOutput::Act(SenderAction::Ended(
            SessionEnd::AuthFailed
        ))]
    );
}

#[test]
fn a_frame_that_fails_to_decrypt_ends_the_receiver_session_silently() {
    let (mut s, mut l, _) = handshake(psk(1), psk(1));
    let welcome = l_wire(&l.admit(true)).remove(0);
    to_sender(&mut s, &welcome);
    let mut frame = s.close().unwrap();
    frame[2] ^= 1;
    assert_eq!(to_receiver(&mut l, &frame), [close()]);
}

#[test]
fn a_bad_handshake_message_is_malformed_in_cleartext() {
    let (_, mut l, mut m1) = preambles(psk(1), psk(1));
    m1.truncate(30);
    m1[1] = 28;
    let out = to_receiver(&mut l, &m1);
    assert_eq!(l_wire(&out), [vec![0, 0, 0x10]]);
    assert_eq!(l.state(), ReceiverState::Closed);
    let (_, mut l, _) = preambles(psk(1), psk(1));
    assert_eq!(l_wire(&l.on_refusal(0x12)), [vec![0, 0, 0x10]]);
}

#[test]
fn version_and_magic_failures_follow_the_preamble_rows() {
    let mut l = ReceiverSession::new(psk(1), SUPPORTED, CONFIG);
    let out = l.on_preamble(b"QCVY\x02\x03\0\0");
    assert_eq!(l_wire(&out), [b"QCVY\x00\x01\x01\x01".to_vec()]);
    assert_eq!(l.state(), ReceiverState::Closed);
    let (mut s, _) = SenderSession::new(
        psk(1),
        VersionRange {
            lowest: 2,
            highest: 3,
        },
    );
    let refused = s.on_preamble(b"QCVY\x00\x01\x01\x01");
    assert_eq!(
        refused,
        [SenderOutput::Act(SenderAction::Ended(
            SessionEnd::VersionRefused {
                receiver: SUPPORTED,
                sender: VersionRange {
                    lowest: 2,
                    highest: 3
                },
            }
        ))]
    );
    for bad in [b"QCVZ\x01\x01\0\0", b"QCVY\x02\x01\0\0"] {
        let mut l = ReceiverSession::new(psk(1), SUPPORTED, CONFIG);
        assert_eq!(l.on_preamble(bad), [close()]);
    }
}

#[test]
fn an_admission_refusal_in_the_receiver_preamble_ends_the_sender_as_refused() {
    for reason in [Reason::AuthFailed, Reason::ClockSkew] {
        let (mut s, _) = SenderSession::new(psk(1), SUPPORTED);
        let reply = crate::preamble::refusing_preamble(reason, SUPPORTED);
        let end = SessionEnd::Refused(reason.into());
        assert!(!end.retry(), "{reason}");
        assert_eq!(
            s.on_preamble(&reply),
            [SenderOutput::Act(SenderAction::Ended(end))]
        );
    }
}

#[test]
fn handshake_deadline_and_shutdown_refuse_in_cleartext() {
    let mut l = ReceiverSession::new(psk(1), SUPPORTED, CONFIG);
    assert_eq!(l.deadline_expired(), [close()]);
    let (_, mut l, _) = preambles(psk(1), psk(1));
    assert_eq!(l_wire(&l.deadline_expired()), [vec![0, 0, 0x12]]);
    let (_, mut l, _) = preambles(psk(1), psk(1));
    assert_eq!(l_wire(&l.shutting_down()), [vec![0, 0, 0x14]]);
    let (mut s, mut l, _) = handshake(psk(1), psk(1));
    let welcome = l_wire(&l.admit(true)).remove(0);
    to_sender(&mut s, &welcome);
    let error = l_wire(&l.shutting_down()).remove(0);
    let code = ReasonCode::from(Reason::ShuttingDown);
    assert_eq!(
        to_sender(&mut s, &error),
        [SenderOutput::Act(SenderAction::Ended(SessionEnd::Refused(
            code
        )))]
    );
}
