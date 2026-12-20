//! Receiver log text for a connection that was not admitted or whose
//! handshake failed: a phrase from the receiver's side, with the reason name in
//! parentheses, so a script can still match the name.

use qconvoy_proto::admission::{NotAdmitted, WINDOW_MS};
use qconvoy_proto::limits::{ID_WINDOW_FUTURE_MS, ID_WINDOW_PAST_MS};
use qconvoy_proto::reason::Reason;

const HOUR_MS: u64 = 3600 * 1000;

/// The cause of a first flight that is not admitted.
pub(crate) fn not_admitted(n: NotAdmitted) -> String {
    match n {
        NotAdmitted::Malformed => MALFORMED_PREAMBLE.into(),
        NotAdmitted::VersionUnsupported(_) => describe_reason(Reason::VersionUnsupported),
        NotAdmitted::WrongKey => describe_reason(Reason::AuthFailed),
        NotAdmitted::ClockSkew => describe_reason(Reason::ClockSkew),
    }
}

/// The cause of a first preamble that is not a QConvoy sender's.
pub(crate) const MALFORMED_PREAMBLE: &str = "not a QConvoy sender";

/// The cause of a first flight whose block repeats an admitted one.
pub(crate) fn replayed() -> String {
    format!(
        "a copy of an earlier connection's first message ({})",
        Reason::AuthFailed.name()
    )
}

/// `<phrase> (<NAME>)` for a reason this receiver refused a sender with.
pub(crate) fn describe_reason(reason: Reason) -> String {
    format!("{} ({})", phrase(reason), reason.name())
}

/// What happened, from the receiver's side.
fn phrase(reason: Reason) -> String {
    match reason {
        Reason::VersionUnsupported => {
            "the sender supports no protocol version this receiver supports; update the older \
             QConvoy"
                .into()
        }
        Reason::AuthFailed => "the sender holds a different key".into(),
        Reason::ClockSkew => format!(
            "this computer's clock and the sender's differ by more than {} minutes",
            WINDOW_MS / 60_000
        ),
        Reason::MalformedFrame => "this receiver could not read a message from the sender".into(),
        Reason::UnexpectedFrame => "the sender sent a message out of order".into(),
        Reason::Timeout => "the sender did not answer in time".into(),
        Reason::TooManySessions => "this receiver has as many connections as it accepts".into(),
        Reason::ShuttingDown => "this receiver is stopping".into(),
        Reason::Displaced => "a newer connection is sending the same file".into(),
        Reason::NameInvalid => "this receiver does not accept the file name".into(),
        Reason::MetadataInvalid => "this receiver does not accept the file's details".into(),
        Reason::TooLarge => "the file is larger than this receiver accepts".into(),
        Reason::InsufficientSpace => "this receiver does not have enough disk space".into(),
        Reason::IdConflict => {
            "this receiver already landed a different version of this file".into()
        }
        Reason::IdOutOfWindow => format!(
            "the send began more than {} days ago, or the sender's clock is more than {} hours \
             ahead of this computer's",
            ID_WINDOW_PAST_MS / (24 * HOUR_MS),
            ID_WINDOW_FUTURE_MS / HOUR_MS
        ),
        Reason::InProgress => "another connection is landing the same file".into(),
        Reason::HashMismatch => "the data received does not match the file".into(),
        Reason::StagingFailed => "this receiver could not write to its staging folder".into(),
        Reason::LandingFailed => {
            "this receiver could not place the file in its landing folder".into()
        }
        Reason::LandedRecordsFull => {
            "this receiver keeps as many landed-file records as it allows".into()
        }
    }
}

#[cfg(test)]
mod tests {
    use qconvoy_proto::preamble::receiver_preamble;
    use qconvoy_proto::preamble::{SUPPORTED, VersionRange};

    use super::*;

    #[test]
    fn every_reason_has_a_distinct_phrase_and_keeps_its_name() {
        let mut phrases = Vec::new();
        for reason in Reason::ALL {
            let p = phrase(reason);
            assert!(!p.is_empty() && p.is_ascii(), "{p}");
            assert_eq!(describe_reason(reason), format!("{p} ({})", reason.name()));
            phrases.push(p);
        }
        phrases.sort();
        phrases.dedup();
        assert_eq!(phrases.len(), Reason::ALL.len());
    }

    #[test]
    fn every_admission_failure_has_a_phrase() {
        let other = VersionRange {
            lowest: 9,
            highest: 9,
        };
        let (reply, _) = receiver_preamble(other, SUPPORTED);
        assert_eq!(not_admitted(NotAdmitted::Malformed), "not a QConvoy sender");
        assert_eq!(
            not_admitted(NotAdmitted::VersionUnsupported(reply)),
            "the sender supports no protocol version this receiver supports; update the older \
             QConvoy (VERSION_UNSUPPORTED)"
        );
        assert_eq!(
            not_admitted(NotAdmitted::WrongKey),
            "the sender holds a different key (AUTH_FAILED)"
        );
        assert_eq!(
            not_admitted(NotAdmitted::ClockSkew),
            "this computer's clock and the sender's differ by more than 10 minutes (CLOCK_SKEW)"
        );
        assert_eq!(
            replayed(),
            "a copy of an earlier connection's first message (AUTH_FAILED)"
        );
    }
}
