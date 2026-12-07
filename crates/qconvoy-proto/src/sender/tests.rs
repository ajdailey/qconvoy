//! One or more tests per row of the sender action table.

use super::*;
use crate::reason::Reason;

const NOW: u64 = 1_764_288_000_000;

fn id() -> MessageId {
    MessageId::new_v7(NOW, [5; 10])
}

fn offer(size: u64) -> Offer {
    Offer {
        id: id(),
        size,
        name: b"a.txt".to_vec(),
        extras: Vec::new(),
    }
}

fn enc(frame: Frame) -> Vec<u8> {
    frame.encode().unwrap()
}

fn welcomed() -> SenderMachine {
    let mut m = SenderMachine::new();
    assert_eq!(m.deadline(), Some(Deadline::new(DeadlineKind::Welcome, 0)));
    let w = enc(Frame::Welcome {
        max_file_size: 0,
        resume_retention_secs: 86_400,
    });
    assert_eq!(
        m.on_plaintext(&w),
        [SenderAction::Welcomed(Welcome {
            max_file_size: 0,
            resume_retention_secs: 86_400
        })]
    );
    m
}

fn offered(size: u64) -> SenderMachine {
    let mut m = welcomed();
    assert_eq!(m.offer(offer(size)), Ok(Frame::Offer(offer(size))));
    assert_eq!(
        m.deadline(),
        Some(Deadline::new(DeadlineKind::OfferReply, 0))
    );
    m
}

fn sending(size: u64, first_chunk: u64) -> SenderMachine {
    let mut m = offered(size);
    let accept = enc(Frame::Accept {
        id: id(),
        first_chunk,
    });
    assert_eq!(
        m.on_plaintext(&accept),
        [SenderAction::Accepted { first_chunk }]
    );
    m
}

fn nak(reason: Reason) -> Vec<u8> {
    enc(Frame::Nak {
        id: id(),
        reason: reason.into(),
        text: Vec::new(),
    })
}

fn error(reason: Reason) -> Vec<u8> {
    enc(Frame::Error {
        reason: reason.into(),
        text: Vec::new(),
    })
}

fn outcome(o: Outcome, end: SessionEnd) -> Vec<SenderAction> {
    vec![SenderAction::Outcome(o), SenderAction::Ended(end)]
}

#[test]
fn accept_then_chunks_then_digest_then_ack() {
    let mut m = sending(32_768 + 1, 0);
    assert_eq!(m.deadline(), None);
    assert_eq!(m.next_chunk(), Some(0));
    assert!(m.digest([0; 32]).is_err());
    assert!(m.data(&[0; 1]).is_err());
    assert_eq!(m.data(&[7; 32_768]), Ok(Frame::Data(vec![7; 32_768])));
    assert_eq!(m.next_chunk(), Some(1));
    m.data(&[7]).unwrap();
    assert_eq!(m.next_chunk(), None);
    assert!(m.data(&[7]).is_err());
    assert_eq!(m.digest([9; 32]), Ok(Frame::Digest([9; 32])));
    assert_eq!(m.state(), SenderState::AwaitingOutcome);
    assert_eq!(m.deadline(), Some(Deadline::new(DeadlineKind::Outcome, 0)));
    let ack = enc(Frame::Ack {
        id: id(),
        landed: Landed::ThisSession,
        hash: [9; 32],
        name: b"a.txt".to_vec(),
    });
    assert_eq!(
        m.on_plaintext(&ack),
        [SenderAction::Outcome(Outcome::Landed {
            name: b"a.txt".to_vec(),
            earlier: false,
            hash: [9; 32]
        })]
    );
    assert_eq!(m.state(), SenderState::Idle);
    assert_eq!(m.close(), Ok(Frame::Close));
    assert_eq!(m.state(), SenderState::Closed);
}

#[test]
fn a_duplicate_ack_reports_landed_earlier() {
    let mut m = offered(10);
    let ack = enc(Frame::Ack {
        id: id(),
        landed: Landed::Earlier,
        hash: [4; 32],
        name: b"b.txt".to_vec(),
    });
    assert_eq!(
        m.on_plaintext(&ack),
        [SenderAction::Outcome(Outcome::Landed {
            name: b"b.txt".to_vec(),
            earlier: true,
            hash: [4; 32]
        })]
    );
}

#[test]
fn naks_are_retried_or_failed_by_reason() {
    for (reason, retry) in [
        (Reason::InProgress, true),
        (Reason::InsufficientSpace, true),
        (Reason::LandedRecordsFull, true),
        (Reason::NameInvalid, false),
        (Reason::IdConflict, false),
    ] {
        let mut m = offered(10);
        let expected = if retry {
            Outcome::Retry(Some(reason.into()))
        } else {
            Outcome::Failed(Failure::Refused(reason.into()))
        };
        assert_eq!(
            m.on_plaintext(&nak(reason)),
            [SenderAction::Outcome(expected)]
        );
        assert_eq!(m.state(), SenderState::Idle);
    }
    let mut m = offered(10);
    let unknown = enc(Frame::Nak {
        id: id(),
        reason: ReasonCode(0x7e),
        text: Vec::new(),
    });
    assert_eq!(
        m.on_plaintext(&unknown),
        [SenderAction::Outcome(Outcome::Failed(Failure::Refused(
            ReasonCode(0x7e)
        )))]
    );
}

#[test]
fn hash_mismatch_is_retried_only_after_a_resume() {
    for (first_chunk, retry) in [(0, false), (1, true)] {
        let mut m = sending(32_768 * 2, first_chunk);
        while m.next_chunk().is_some() {
            m.data(&[0; 32_768]).unwrap();
        }
        m.digest([0; 32]).unwrap();
        let code = Reason::HashMismatch.into();
        let expected = if retry {
            Outcome::Retry(Some(code))
        } else {
            Outcome::Failed(Failure::Refused(code))
        };
        assert_eq!(
            m.on_plaintext(&nak(Reason::HashMismatch)),
            [SenderAction::Outcome(expected)]
        );
    }
}

#[test]
fn errors_and_losses_before_digest_retry_or_fail() {
    let mut m = sending(10, 0);
    assert_eq!(
        m.on_plaintext(&error(Reason::Timeout)),
        outcome(
            Outcome::Retry(Some(Reason::Timeout.into())),
            SessionEnd::Refused(Reason::Timeout.into())
        )
    );
    let mut m = sending(10, 0);
    assert_eq!(
        m.on_plaintext(&error(Reason::StagingFailed)),
        outcome(
            Outcome::Retry(Some(Reason::StagingFailed.into())),
            SessionEnd::Refused(Reason::StagingFailed.into())
        )
    );
    let mut m = sending(10, 0);
    assert_eq!(
        m.on_plaintext(&error(Reason::Displaced)),
        outcome(
            Outcome::Failed(Failure::Refused(Reason::Displaced.into())),
            SessionEnd::Refused(Reason::Displaced.into())
        )
    );
    let mut m = sending(10, 0);
    assert_eq!(
        m.connection_lost(),
        outcome(Outcome::Retry(None), SessionEnd::Lost)
    );
    let mut m = offered(10);
    assert_eq!(
        m.deadline_expired(),
        outcome(
            Outcome::Retry(None),
            SessionEnd::TimedOut(DeadlineKind::OfferReply)
        )
    );
}

#[test]
fn errors_and_losses_after_digest_are_outcome_unknown() {
    let after_digest = || {
        let mut m = sending(0, 0);
        m.digest([0; 32]).unwrap();
        m
    };
    let mut m = after_digest();
    assert_eq!(
        m.on_plaintext(&error(Reason::ShuttingDown)),
        outcome(
            Outcome::Unknown(Some(Reason::ShuttingDown.into())),
            SessionEnd::Refused(Reason::ShuttingDown.into())
        )
    );
    let mut m = after_digest();
    assert_eq!(
        m.on_plaintext(&error(Reason::MalformedFrame)),
        outcome(
            Outcome::Unknown(Some(Reason::MalformedFrame.into())),
            SessionEnd::Refused(Reason::MalformedFrame.into())
        )
    );
    let mut m = after_digest();
    assert_eq!(
        m.connection_lost(),
        outcome(Outcome::Unknown(None), SessionEnd::Lost)
    );
    let mut m = after_digest();
    assert_eq!(
        m.deadline_expired(),
        outcome(
            Outcome::Unknown(None),
            SessionEnd::TimedOut(DeadlineKind::Outcome)
        )
    );
    let mut m = after_digest();
    assert!(m.abort(Disposition::Retain).is_err());
}

#[test]
fn abort_is_valid_only_while_sending() {
    let mut m = sending(10, 0);
    assert_eq!(
        m.abort(Disposition::Retain),
        Ok(Frame::Abort {
            id: id(),
            disposition: Disposition::Retain
        })
    );
    assert_eq!(m.state(), SenderState::Idle);
    assert!(welcomed().abort(Disposition::Discard).is_err());
    assert!(offered(1).offer(offer(1)).is_err());
    assert!(SenderMachine::new().offer(offer(1)).is_err());
    assert!(offered(1).close().is_err());
}

#[test]
fn receiver_protocol_violations_send_error() {
    let mut m = offered(10);
    let wrong_id = enc(Frame::Accept {
        id: MessageId::new_v7(NOW, [6; 10]),
        first_chunk: 0,
    });
    assert_eq!(
        m.on_plaintext(&wrong_id),
        [
            SenderAction::Send(Frame::Error {
                reason: Reason::UnexpectedFrame.into(),
                text: Vec::new()
            }),
            SenderAction::Outcome(Outcome::Failed(Failure::Protocol(Reason::UnexpectedFrame))),
            SenderAction::Ended(SessionEnd::Sent(Reason::UnexpectedFrame)),
        ]
    );
    let mut m = offered(10);
    let past_end = enc(Frame::Accept {
        id: id(),
        first_chunk: 2,
    });
    assert_eq!(
        m.on_plaintext(&past_end).last(),
        Some(&SenderAction::Ended(SessionEnd::Sent(
            Reason::MalformedFrame
        )))
    );
    let mut m = welcomed();
    assert_eq!(
        m.on_plaintext(&[0x13, 1]).last(),
        Some(&SenderAction::Ended(SessionEnd::Sent(
            Reason::UnexpectedFrame
        )))
    );
    let mut m = sending(10, 0);
    assert_eq!(
        m.on_plaintext(&[0x15, 0]).last(),
        Some(&SenderAction::Ended(SessionEnd::Sent(
            Reason::UnexpectedFrame
        ))),
        "a frame not valid in the state is unexpected even when malformed"
    );
    let mut m = welcomed();
    assert_eq!(
        m.on_plaintext(&enc(Frame::Close)),
        [SenderAction::Ended(SessionEnd::Closed)]
    );
    assert_eq!(m.on_plaintext(&enc(Frame::Close)), []);
}

#[test]
fn session_end_retry_follows_the_reason_table() {
    assert!(SessionEnd::Refused(Reason::TooManySessions.into()).retry());
    assert!(SessionEnd::Lost.retry());
    assert!(!SessionEnd::Refused(Reason::AuthFailed.into()).retry());
    assert!(!SessionEnd::AuthFailed.retry());
}
