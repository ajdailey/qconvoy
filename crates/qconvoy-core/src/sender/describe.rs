//! Operator text for a session end and a refusal reason: a phrase with the
//! reason name in parentheses, so a script can still match the name.

use std::net::SocketAddr;

use qconvoy_proto::admission::WINDOW_MS;
use qconvoy_proto::deadline::DeadlineKind;
use qconvoy_proto::limits::{ID_WINDOW_FUTURE_MS, ID_WINDOW_PAST_MS};
use qconvoy_proto::reason::{Reason, ReasonCode};
use qconvoy_proto::sender::SessionEnd;

const HOUR_MS: u64 = 3600 * 1000;

/// Operator text for a session end.
pub fn describe_end(end: &SessionEnd) -> String {
    match end {
        SessionEnd::Closed => "closed".into(),
        SessionEnd::Refused(code) => describe_refusal(*code),
        SessionEnd::VersionRefused { receiver, sender } => format!(
            "no common protocol version (receiver {}-{}, sender {}-{})",
            receiver.lowest, receiver.highest, sender.lowest, sender.highest
        ),
        SessionEnd::Sent(r) => describe_sent(*r),
        SessionEnd::BadPeer => "not a QConvoy receiver, or the handshake failed".into(),
        SessionEnd::AuthFailed => "the receiver holds a different key".into(),
        SessionEnd::Lost => "connection lost".into(),
        SessionEnd::TimedOut(kind) => format!("timed out waiting for {}", waited_for(*kind)),
    }
}

/// The text of an `ERROR` this sender sent: what the receiver sent wrong, and
/// the reason name.
pub(super) fn describe_sent(reason: Reason) -> String {
    let what = match reason {
        Reason::MalformedFrame => "the receiver sent a message this sender could not read",
        Reason::UnexpectedFrame => "the receiver sent a message out of order",
        _ => "this sender ended the connection",
    };
    format!("{what} ({})", reason.name())
}

/// The item text of a cancel after the whole file was sent.
pub(super) const CANCELED_UNCONFIRMED: &str =
    "canceled after the whole file was sent, before the receiver confirmed it";

/// The item text of a cancel after an earlier attempt sent the whole file and
/// had no confirmation.
pub(super) const CANCELED_EARLIER_UNCONFIRMED: &str =
    "canceled after an earlier attempt sent the whole file, before the receiver confirmed it";

/// The text of a failed attempt against `peer`: what failed, then the session
/// end unless that text already shows the same reason.
pub(super) struct Why {
    pub peer: SocketAddr,
    pub end: Option<SessionEnd>,
}

impl Why {
    /// `what`, then the session end.
    pub fn text(&self, what: &str) -> String {
        self.join(what, None)
    }

    /// A refusal that finished the item.
    pub fn refused(&self, code: ReasonCode) -> String {
        self.join(&describe_refusal(code), Some(SessionEnd::Refused(code)))
    }

    /// An `ERROR` this sender sent.
    pub fn protocol(&self, reason: Reason) -> String {
        self.join(&describe_sent(reason), Some(SessionEnd::Sent(reason)))
    }

    /// A retry: the receiver's reason, else the session end.
    pub fn retry(&self, code: Option<ReasonCode>) -> String {
        let (what, shown) = self.reply(code);
        self.join(&what, shown)
    }

    /// No outcome after `DIGEST`: the receiver's reason, else the session end.
    pub fn unknown(&self, code: Option<ReasonCode>) -> String {
        let (what, shown) = self.reply(code);
        self.join(
            &format!("the receiver did not confirm that the file landed: {what}"),
            shown,
        )
    }

    fn reply(&self, code: Option<ReasonCode>) -> (String, Option<SessionEnd>) {
        match (code, self.end) {
            (Some(c), _) => (describe_code(c), Some(SessionEnd::Refused(c))),
            (None, Some(e)) => (describe_end(&e), Some(e)),
            (None, None) => ("the receiver did not reply".into(), None),
        }
    }

    fn join(&self, what: &str, shown: Option<SessionEnd>) -> String {
        match self.end.filter(|e| Some(*e) != shown) {
            Some(e) => format!("{}: {what}: {}", self.peer, describe_end(&e)),
            None => format!("{}: {what}", self.peer),
        }
    }
}

/// What a deadline of `kind` waits for.
fn waited_for(kind: DeadlineKind) -> &'static str {
    match kind {
        DeadlineKind::Handshake => "the handshake to finish",
        DeadlineKind::Welcome => "the receiver to accept the connection",
        DeadlineKind::Idle => "the next file",
        DeadlineKind::FirstData => "the file's first data",
        DeadlineKind::DataGap => "more of the file's data",
        DeadlineKind::Digest => "the end of the file",
        DeadlineKind::OfferReply => "the receiver's answer to the file offer",
        DeadlineKind::Outcome => "the receiver to confirm that the file landed",
    }
}

/// `refused: ` and [`describe_code`]: the text of a receiver's refusal.
pub fn describe_refusal(code: ReasonCode) -> String {
    format!("refused: {}", describe_code(code))
}

/// A reason's phrase and name, such as `the receiver is stopping
/// (SHUTTING_DOWN)`, or `unknown reason 0x..` for a code version 1 does not
/// define.
pub fn describe_code(code: ReasonCode) -> String {
    code.known().map_or_else(
        || format!("unknown reason 0x{:02x}", code.0),
        |r| format!("{} ({})", phrase(r), r.name()),
    )
}

/// What happened, from the sender's side, and what to do where the operator can act.
fn phrase(reason: Reason) -> String {
    match reason {
        Reason::VersionUnsupported => {
            "the receiver supports no protocol version this sender supports; update the older \
             QConvoy"
                .into()
        }
        Reason::AuthFailed => "the receiver holds a different key".into(),
        Reason::ClockSkew => format!(
            "this computer's clock and the receiver's differ by more than {} minutes",
            WINDOW_MS / 60_000
        ),
        Reason::MalformedFrame => "the receiver could not read a message from this sender".into(),
        Reason::UnexpectedFrame => "the receiver got a message out of order".into(),
        Reason::Timeout => "the receiver waited too long and closed the connection".into(),
        Reason::TooManySessions => "the receiver has as many connections as it accepts".into(),
        Reason::ShuttingDown => "the receiver is stopping".into(),
        Reason::Displaced => "a newer connection is sending the same file".into(),
        Reason::NameInvalid => "the receiver does not accept the file name".into(),
        Reason::MetadataInvalid => "the receiver does not accept the file's details".into(),
        Reason::TooLarge => "the file is larger than the receiver accepts".into(),
        Reason::InsufficientSpace => "the receiver does not have enough disk space".into(),
        Reason::IdConflict => "the receiver already landed a different version of this file".into(),
        Reason::IdOutOfWindow => format!(
            "this send began more than {} days ago, or this computer's clock is more than {} \
             hours ahead of the receiver's",
            ID_WINDOW_PAST_MS / (24 * HOUR_MS),
            ID_WINDOW_FUTURE_MS / HOUR_MS
        ),
        Reason::InProgress => "another connection is landing the same file".into(),
        Reason::HashMismatch => "the data the receiver got does not match the file".into(),
        Reason::StagingFailed => "the receiver could not write to its staging folder".into(),
        Reason::LandingFailed => {
            "the receiver could not place the file in its landing folder".into()
        }
        Reason::LandedRecordsFull => {
            "the receiver keeps as many landed-file records as it allows".into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_reason_has_a_phrase_and_keeps_its_name() {
        let mut phrases = Vec::new();
        for reason in Reason::ALL {
            let text = describe_code(reason.into());
            let p = phrase(reason);
            assert!(!p.is_empty() && p.is_ascii(), "{text}");
            assert_eq!(text, format!("{p} ({})", reason.name()));
            phrases.push(p);
        }
        phrases.sort();
        phrases.dedup();
        assert_eq!(phrases.len(), Reason::ALL.len(), "each phrase is distinct");
    }

    #[test]
    fn the_window_phrases_state_the_protocol_limits() {
        assert_eq!(
            describe_refusal(Reason::ClockSkew.into()),
            "refused: this computer's clock and the receiver's differ by more than 10 minutes \
             (CLOCK_SKEW)"
        );
        assert_eq!(
            describe_code(Reason::IdOutOfWindow.into()),
            "this send began more than 7 days ago, or this computer's clock is more than 24 \
             hours ahead of the receiver's (ID_OUT_OF_WINDOW)"
        );
    }

    #[test]
    fn every_deadline_kind_has_a_distinct_word() {
        let kinds = [
            DeadlineKind::Handshake,
            DeadlineKind::Welcome,
            DeadlineKind::Idle,
            DeadlineKind::FirstData,
            DeadlineKind::DataGap,
            DeadlineKind::Digest,
            DeadlineKind::OfferReply,
            DeadlineKind::Outcome,
        ];
        let mut words: Vec<&str> = kinds.into_iter().map(waited_for).collect();
        assert!(words.iter().all(|w| !w.is_empty() && w.is_ascii()));
        words.sort_unstable();
        words.dedup();
        assert_eq!(words.len(), kinds.len());
        assert_eq!(
            describe_end(&SessionEnd::TimedOut(DeadlineKind::Welcome)),
            "timed out waiting for the receiver to accept the connection"
        );
    }

    #[test]
    fn a_sent_error_names_what_the_receiver_sent() {
        assert_eq!(
            describe_end(&SessionEnd::Sent(Reason::MalformedFrame)),
            "the receiver sent a message this sender could not read (MALFORMED_FRAME)"
        );
        assert_eq!(
            describe_end(&SessionEnd::Sent(Reason::UnexpectedFrame)),
            "the receiver sent a message out of order (UNEXPECTED_FRAME)"
        );
    }

    #[test]
    fn a_failure_shows_its_reason_once() {
        let peer: SocketAddr = "192.0.2.1:7000".parse().unwrap();
        let code = ReasonCode::from(Reason::ShuttingDown);
        let why = Why {
            peer,
            end: Some(SessionEnd::Refused(code)),
        };
        let stopping = "the receiver is stopping (SHUTTING_DOWN)";
        assert_eq!(why.refused(code), format!("{peer}: refused: {stopping}"));
        assert_eq!(why.retry(Some(code)), format!("{peer}: {stopping}"));
        assert_eq!(
            why.unknown(None),
            format!(
                "{peer}: the receiver did not confirm that the file landed: refused: {stopping}"
            )
        );
        let other = ReasonCode::from(Reason::TooLarge);
        assert_eq!(
            why.refused(other),
            format!(
                "{peer}: refused: the file is larger than the receiver accepts (TOO_LARGE): \
                 refused: {stopping}"
            )
        );
        let sent = Why {
            peer,
            end: Some(SessionEnd::Sent(Reason::UnexpectedFrame)),
        };
        assert_eq!(
            sent.protocol(Reason::UnexpectedFrame),
            format!("{peer}: the receiver sent a message out of order (UNEXPECTED_FRAME)")
        );
        let lost = Why {
            peer,
            end: Some(SessionEnd::Lost),
        };
        assert_eq!(lost.retry(None), format!("{peer}: connection lost"));
        assert_eq!(
            Why { peer, end: None }.retry(None),
            format!("{peer}: the receiver did not reply")
        );
    }

    #[test]
    fn each_unconfirmed_cancel_names_the_attempt_that_sent_the_file() {
        assert_eq!(
            CANCELED_UNCONFIRMED,
            "canceled after the whole file was sent, before the receiver confirmed it"
        );
        assert_eq!(
            CANCELED_EARLIER_UNCONFIRMED,
            "canceled after an earlier attempt sent the whole file, before the receiver \
             confirmed it"
        );
    }

    #[test]
    fn an_unknown_code_keeps_its_number() {
        assert_eq!(describe_code(ReasonCode(0xee)), "unknown reason 0xee");
        assert_eq!(
            describe_refusal(ReasonCode(0x7f)),
            "refused: unknown reason 0x7f"
        );
    }
}
