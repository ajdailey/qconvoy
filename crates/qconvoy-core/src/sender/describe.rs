//! Operator text for a session end and a refusal reason: a phrase with the
//! reason name in parentheses, so a script can still match the name.

use qconvoy_proto::admission::WINDOW_MS;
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
        SessionEnd::Sent(r) => format!("receiver broke the protocol ({r})"),
        SessionEnd::BadPeer => "not a QConvoy receiver, or the handshake failed".into(),
        SessionEnd::AuthFailed => "the receiver holds a different key".into(),
        SessionEnd::Lost => "connection lost".into(),
        SessionEnd::TimedOut(kind) => format!("timed out ({kind:?})"),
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
    fn an_unknown_code_keeps_its_number() {
        assert_eq!(describe_code(ReasonCode(0xee)), "unknown reason 0xee");
        assert_eq!(
            describe_refusal(ReasonCode(0x7f)),
            "refused: unknown reason 0x7f"
        );
    }
}
