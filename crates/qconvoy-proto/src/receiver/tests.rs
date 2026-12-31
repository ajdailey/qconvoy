//! One or more tests per row of the receiver state table.

use super::*;
use crate::frame::ExtraField;

const NOW: u64 = 1_764_288_000_000;
const CONFIG: ReceiverConfig = ReceiverConfig {
    max_file_size: 1 << 40,
    resume_retention_secs: 86_400,
};

fn id() -> MessageId {
    MessageId::new_v7(NOW, [5; 10])
}

fn records() -> OfferRecords {
    OfferRecords {
        now_unix_ms: NOW,
        landed: None,
        staged: None,
        elsewhere: Elsewhere::None,
        free_bytes: u64::MAX,
        landed_full: false,
    }
}

fn offer(size: u64) -> Vec<u8> {
    Frame::Offer(Offer {
        id: id(),
        size,
        name: b"a.txt".to_vec(),
        extras: vec![ExtraField {
            key: b"note".to_vec(),
            value: b"mock".to_vec(),
        }],
    })
    .encode()
    .unwrap()
}

fn enc(frame: Frame) -> Vec<u8> {
    frame.encode().unwrap()
}

fn error(reason: Reason) -> Action {
    Action::Send(Frame::Error {
        reason: reason.into(),
        text: Vec::new(),
    })
}

fn nak(reason: Reason) -> Vec<Action> {
    vec![Action::Send(Frame::Nak {
        id: id(),
        reason: reason.into(),
        text: Vec::new(),
    })]
}

fn accept(first_chunk: u64) -> Action {
    Action::Send(Frame::Accept {
        id: id(),
        first_chunk,
    })
}

fn begin(size: u64, first_chunk: u64) -> Action {
    Action::Begin(Transfer {
        id: id(),
        size,
        offered_name: b"a.txt".to_vec(),
        landed_name: "a.txt".to_string(),
        first_chunk,
    })
}

fn started() -> ReceiverMachine {
    let (m, actions) = ReceiverMachine::start(CONFIG);
    assert_eq!(
        actions,
        [Action::Send(Frame::Welcome {
            max_file_size: 1 << 40,
            resume_retention_secs: 86_400
        })]
    );
    m
}

/// A machine in `RECEIVING` for a file of `size` bytes from chunk 0.
fn receiving(size: u64) -> ReceiverMachine {
    let mut m = started();
    assert_eq!(
        m.on_plaintext(&offer(size)),
        [Action::LookUp { id: id(), size }]
    );
    m.resolve_offer(&records());
    m
}

fn chunk(len: usize) -> Vec<u8> {
    enc(Frame::Data(vec![0x5a; len]))
}

#[test]
fn an_accepted_offer_receives_every_chunk_and_lands() {
    let size = 32_768 + 10;
    let mut m = started();
    assert_eq!(m.deadline(), Some(Deadline::new(DeadlineKind::Idle, 0)));
    m.on_plaintext(&offer(size));
    assert_eq!(m.state(), ReceiverState::Idle);
    assert_eq!(m.deadline(), None);
    assert_eq!(m.resolve_offer(&records()), [begin(size, 0), accept(0)]);
    assert_eq!(m.state(), ReceiverState::Receiving);
    assert_eq!(m.deadline().map(|d| d.kind), Some(DeadlineKind::FirstData));
    let staged = m.on_plaintext(&chunk(32_768));
    assert!(matches!(&staged[..], [Action::Stage { index: 0, data, .. }] if data.len() == 32_768));
    assert_eq!(m.deadline().map(|d| d.kind), Some(DeadlineKind::DataGap));
    m.on_plaintext(&chunk(10));
    assert_eq!(m.state(), ReceiverState::AwaitingDigest);
    assert_eq!(m.deadline(), Some(Deadline::new(DeadlineKind::Digest, 0)));
    assert_eq!(
        m.on_plaintext(&enc(Frame::Digest([1; 32]))),
        [Action::Land {
            id: id(),
            hash: [1; 32]
        }]
    );
    assert_eq!(m.state(), ReceiverState::Landing);
    assert_eq!(m.deadline(), None);
    assert_eq!(
        m.landing_finished(Ok("a (1).txt".to_string())),
        [Action::Send(Frame::Ack {
            id: id(),
            landed: Landed::ThisSession,
            hash: [1; 32],
            name: b"a (1).txt".to_vec()
        })]
    );
    assert_eq!(m.state(), ReceiverState::Idle);
}

#[test]
fn a_zero_byte_file_goes_straight_to_awaiting_digest() {
    let m = receiving(0);
    assert_eq!(m.state(), ReceiverState::AwaitingDigest);
}

#[test]
fn a_landed_id_with_the_same_size_is_acked_as_landed_earlier() {
    let mut m = started();
    m.on_plaintext(&offer(10));
    let r = OfferRecords {
        landed: Some(LandedRecord {
            size: 10,
            landed_name: "a.txt".to_string(),
            hash: [3; 32],
        }),
        ..records()
    };
    assert_eq!(
        m.resolve_offer(&r),
        [Action::Send(Frame::Ack {
            id: id(),
            landed: Landed::Earlier,
            hash: [3; 32],
            name: b"a.txt".to_vec()
        })]
    );
    assert_eq!(m.state(), ReceiverState::Idle);
}

#[test]
fn refused_offers_are_naked_and_stay_idle() {
    let cases: Vec<(OfferRecords, u64, Reason)> = vec![
        (
            OfferRecords {
                landed: Some(LandedRecord {
                    size: 11,
                    landed_name: "a.txt".to_string(),
                    hash: [3; 32],
                }),
                ..records()
            },
            10,
            Reason::IdConflict,
        ),
        (
            OfferRecords {
                elsewhere: Elsewhere::Landing,
                ..records()
            },
            10,
            Reason::InProgress,
        ),
        (
            OfferRecords {
                free_bytes: 9,
                ..records()
            },
            10,
            Reason::InsufficientSpace,
        ),
        (
            OfferRecords {
                landed_full: true,
                ..records()
            },
            0,
            Reason::LandedRecordsFull,
        ),
        (
            OfferRecords {
                landed_full: true,
                free_bytes: 0,
                ..records()
            },
            10,
            Reason::LandedRecordsFull,
        ),
        (
            OfferRecords {
                now_unix_ms: NOW + 8 * 86_400_000,
                ..records()
            },
            10,
            Reason::IdOutOfWindow,
        ),
        (records(), (1 << 40) + 1, Reason::TooLarge),
    ];
    for (r, size, reason) in cases {
        let mut m = started();
        m.on_plaintext(&offer(size));
        assert_eq!(m.resolve_offer(&r), nak(reason), "{reason}");
        assert_eq!(m.state(), ReceiverState::Idle);
    }
}

// The caller claims the id only when the offer begins a transfer, so
// `offer_remaining` must agree with `resolve_offer` on every kind of answer.
#[test]
fn offer_remaining_agrees_with_resolve_offer_and_changes_nothing() {
    let landed = LandedRecord {
        size: 100,
        landed_name: "a.txt".to_string(),
        hash: [3; 32],
    };
    let cases = [
        records(),
        OfferRecords {
            elsewhere: Elsewhere::Transferring,
            ..records()
        },
        OfferRecords {
            landed: Some(landed.clone()),
            ..records()
        },
        OfferRecords {
            landed: Some(LandedRecord { size: 99, ..landed }),
            ..records()
        },
        OfferRecords {
            elsewhere: Elsewhere::Landing,
            ..records()
        },
        OfferRecords {
            landed_full: true,
            ..records()
        },
        OfferRecords {
            free_bytes: 99,
            ..records()
        },
    ];
    for r in cases {
        let mut m = started();
        m.on_plaintext(&offer(100));
        let remaining = m.offer_remaining(&r);
        assert_eq!(m.state(), ReceiverState::Idle);
        let actions = m.resolve_offer(&r);
        let began = actions.iter().any(|a| matches!(a, Action::Begin(_)));
        assert_eq!(remaining, began.then_some(100), "{r:?}");
        assert_eq!(m.offer_remaining(&records()), None, "no offer pending");
    }
}

#[test]
fn a_staged_id_resumes_from_the_confirmed_count() {
    let size = 3 * 32_768;
    let mut m = started();
    m.on_plaintext(&offer(size));
    let r = OfferRecords {
        staged: Some(StagedRecord {
            size,
            confirmed_chunks: 2,
        }),
        free_bytes: 32_768,
        ..records()
    };
    assert_eq!(m.offer_remaining(&r), Some(32_768));
    assert_eq!(m.resolve_offer(&r), [begin(size, 2), accept(2)]);
    m.on_plaintext(&chunk(32_768));
    assert_eq!(m.state(), ReceiverState::AwaitingDigest);
    assert_eq!(m.deadline(), Some(Deadline::new(DeadlineKind::Digest, 2)));
}

#[test]
fn a_fully_staged_id_is_accepted_into_awaiting_digest() {
    let mut m = started();
    m.on_plaintext(&offer(32_768));
    let r = OfferRecords {
        staged: Some(StagedRecord {
            size: 32_768,
            confirmed_chunks: 1,
        }),
        ..records()
    };
    assert_eq!(m.resolve_offer(&r), [begin(32_768, 1), accept(1)]);
    assert_eq!(m.state(), ReceiverState::AwaitingDigest);
}

#[test]
fn a_staged_id_with_another_size_is_discarded_and_restarts() {
    let mut m = started();
    m.on_plaintext(&offer(100));
    let r = OfferRecords {
        staged: Some(StagedRecord {
            size: 99,
            confirmed_chunks: 1,
        }),
        ..records()
    };
    assert_eq!(
        m.resolve_offer(&r),
        [Action::Discard(id()), begin(100, 0), accept(0)]
    );
}

#[test]
fn an_id_transferring_elsewhere_is_displaced_before_accept() {
    let mut m = started();
    m.on_plaintext(&offer(100));
    let r = OfferRecords {
        elsewhere: Elsewhere::Transferring,
        ..records()
    };
    assert_eq!(
        m.resolve_offer(&r),
        [Action::Displace(id()), begin(100, 0), accept(0)]
    );
    let mut old = receiving(100);
    assert_eq!(
        old.displaced(),
        [
            error(Reason::Displaced),
            Action::Release(id()),
            Action::Close
        ]
    );
    assert_eq!(old.state(), ReceiverState::Closed);
    assert_eq!(started().displaced(), []);
}

#[test]
fn close_in_idle_ends_the_session() {
    let mut m = started();
    assert_eq!(m.on_plaintext(&enc(Frame::Close)), [Action::Close]);
    assert_eq!(m.state(), ReceiverState::Closed);
    assert_eq!(m.on_plaintext(&enc(Frame::Close)), []);
}

#[test]
fn abort_discards_or_retains_and_returns_to_idle() {
    for (disposition, action) in [
        (Disposition::Discard, Action::Discard(id())),
        (Disposition::Retain, Action::Release(id())),
    ] {
        for size in [100, 0] {
            let mut m = receiving(size);
            let abort = enc(Frame::Abort {
                id: id(),
                disposition,
            });
            assert_eq!(m.on_plaintext(&abort), std::slice::from_ref(&action));
            assert_eq!(m.state(), ReceiverState::Idle);
        }
    }
}

#[test]
fn frames_out_of_order_are_unexpected_and_retain_staged_data() {
    let retain = [
        error(Reason::UnexpectedFrame),
        Action::Release(id()),
        Action::Close,
    ];
    let mut m = receiving(100);
    assert_eq!(m.on_plaintext(&enc(Frame::Digest([0; 32]))), retain);
    let mut m = receiving(0);
    assert_eq!(m.on_plaintext(&chunk(1)), retain);
    let mut m = receiving(100);
    let other = enc(Frame::Abort {
        id: MessageId::new_v7(NOW, [6; 10]),
        disposition: Disposition::Discard,
    });
    assert_eq!(m.on_plaintext(&other), retain);
    let mut m = receiving(100);
    assert_eq!(m.on_plaintext(&enc(Frame::Close)), retain);
}

#[test]
fn frames_invalid_in_idle_or_landing_are_unexpected() {
    let unexpected = [error(Reason::UnexpectedFrame), Action::Close];
    for frame in [
        chunk(1),
        enc(Frame::Digest([0; 32])),
        enc(Frame::Accept {
            id: id(),
            first_chunk: 0,
        }),
        vec![0x30],
    ] {
        let mut m = started();
        assert_eq!(m.on_plaintext(&frame), unexpected);
    }
    let mut m = receiving(0);
    m.on_plaintext(&enc(Frame::Digest([0; 32])));
    assert_eq!(m.on_plaintext(&offer(0)), unexpected);
    assert_eq!(m.landing_finished(Ok("a.txt".to_string())), []);
    let mut m = started();
    m.on_plaintext(&offer(0));
    assert_eq!(m.on_plaintext(&offer(0)), unexpected);
}

#[test]
fn a_wrong_chunk_length_is_malformed() {
    let mut m = receiving(100);
    assert_eq!(
        m.on_plaintext(&chunk(99)),
        [
            error(Reason::MalformedFrame),
            Action::Release(id()),
            Action::Close
        ]
    );
    let mut m = started();
    assert_eq!(
        m.on_plaintext(&[0x11, 0]),
        [error(Reason::MalformedFrame), Action::Close]
    );
    let mut m = started();
    assert_eq!(
        m.on_plaintext(&[]),
        [error(Reason::MalformedFrame), Action::Close]
    );
}

#[test]
fn landing_failures_are_naked_and_hash_mismatch_discards() {
    for (failure, reason) in [
        (LandingFailure::HashMismatch, Reason::HashMismatch),
        (LandingFailure::StagingFailed, Reason::StagingFailed),
        (LandingFailure::LandingFailed, Reason::LandingFailed),
    ] {
        let mut m = receiving(0);
        m.on_plaintext(&enc(Frame::Digest([0; 32])));
        let mut expected = nak(reason);
        if failure == LandingFailure::HashMismatch {
            expected.insert(0, Action::Discard(id()));
        }
        assert_eq!(m.landing_finished(Err(failure)), expected);
        assert_eq!(m.state(), ReceiverState::Idle);
    }
}

#[test]
fn a_staging_failure_before_digest_ends_the_session_and_retains() {
    let expected = [
        error(Reason::StagingFailed),
        Action::Release(id()),
        Action::Close,
    ];
    let mut m = receiving(100);
    assert_eq!(m.staging_failed(), expected);
    assert_eq!(m.state(), ReceiverState::Closed);
    let mut m = receiving(100);
    m.on_plaintext(&chunk(100));
    assert_eq!(m.state(), ReceiverState::AwaitingDigest);
    assert_eq!(m.staging_failed(), expected);
    let mut m = receiving(0);
    m.on_plaintext(&enc(Frame::Digest([0; 32])));
    assert_eq!(m.staging_failed(), []);
    assert_eq!(m.state(), ReceiverState::Landing);
    assert_eq!(started().staging_failed(), []);
}

#[test]
fn a_received_error_closes_and_retains() {
    let err = enc(Frame::Error {
        reason: Reason::Timeout.into(),
        text: Vec::new(),
    });
    let mut m = receiving(100);
    assert_eq!(m.on_plaintext(&err), [Action::Release(id()), Action::Close]);
    let mut m = started();
    assert_eq!(m.on_plaintext(&err), [Action::Close]);
    let mut m = receiving(0);
    m.on_plaintext(&enc(Frame::Digest([0; 32])));
    assert_eq!(m.on_plaintext(&err), [Action::Close]);
}

#[test]
fn shutdown_deadline_and_connection_loss_end_the_session() {
    let mut m = receiving(100);
    assert_eq!(
        m.shutting_down(),
        [
            error(Reason::ShuttingDown),
            Action::Release(id()),
            Action::Close
        ]
    );
    let mut m = receiving(100);
    assert_eq!(
        m.deadline_expired(),
        [error(Reason::Timeout), Action::Release(id()), Action::Close]
    );
    let mut m = started();
    assert_eq!(
        m.deadline_expired(),
        [error(Reason::Timeout), Action::Close]
    );
    let mut m = receiving(100);
    assert_eq!(m.connection_lost(), [Action::Release(id()), Action::Close]);
    assert_eq!(m.connection_lost(), []);
    let mut m = receiving(0);
    m.on_plaintext(&enc(Frame::Digest([0; 32])));
    assert_eq!(m.deadline_expired(), []);
}
