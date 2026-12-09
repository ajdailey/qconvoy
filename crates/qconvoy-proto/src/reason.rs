//! Refusal reason codes.

use std::fmt;

/// A refusal reason defined by protocol version 1. The list is closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reason {
    /// No version overlap; carried in the receiver preamble.
    VersionUnsupported,
    /// The PSK proof failed: the admission tag, a replayed admission block,
    /// or handshake message 3.
    AuthFailed,
    /// The admission block's time is outside the receiver's window.
    ClockSkew,
    /// A frame broke its layout or a limit.
    MalformedFrame,
    /// A frame type that is unknown or not valid in the current state.
    UnexpectedFrame,
    /// A deadline expired.
    Timeout,
    /// The receiver has no free session slot.
    TooManySessions,
    /// The receiver is stopping.
    ShuttingDown,
    /// A newer session offered the same message id.
    Displaced,
    /// The offered name is invalid.
    NameInvalid,
    /// The message id or an extra field breaks a metadata rule.
    MetadataInvalid,
    /// The file is larger than the receiver's maximum file size.
    TooLarge,
    /// The staging or landing file system cannot hold the remaining bytes.
    InsufficientSpace,
    /// The id is landed with a different size.
    IdConflict,
    /// The id timestamp is outside the duplicate window.
    IdOutOfWindow,
    /// The id is being landed by another session.
    InProgress,
    /// The staged bytes do not hash to the `DIGEST` hash.
    HashMismatch,
    /// Writing or syncing the staging file failed.
    StagingFailed,
    /// Placing the file in the landing directory failed.
    LandingFailed,
    /// The id is not landed and the receiver holds as many landed records as it keeps.
    LandedRecordsFull,
}

/// Whether a sender retries a message after a reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Retry {
    /// Report the message failed.
    No,
    /// Retry the same message id.
    Yes,
    /// Retry only when the failed transfer resumed a staged prefix.
    AfterResume,
}

impl Reason {
    /// Every reason, in code order.
    pub const ALL: [Reason; 20] = [
        Reason::VersionUnsupported,
        Reason::AuthFailed,
        Reason::ClockSkew,
        Reason::MalformedFrame,
        Reason::UnexpectedFrame,
        Reason::Timeout,
        Reason::TooManySessions,
        Reason::ShuttingDown,
        Reason::Displaced,
        Reason::NameInvalid,
        Reason::MetadataInvalid,
        Reason::TooLarge,
        Reason::InsufficientSpace,
        Reason::IdConflict,
        Reason::IdOutOfWindow,
        Reason::InProgress,
        Reason::HashMismatch,
        Reason::StagingFailed,
        Reason::LandingFailed,
        Reason::LandedRecordsFull,
    ];

    /// The wire code.
    pub fn code(self) -> u8 {
        match self {
            Reason::VersionUnsupported => 0x01,
            Reason::AuthFailed => 0x02,
            Reason::ClockSkew => 0x03,
            Reason::MalformedFrame => 0x10,
            Reason::UnexpectedFrame => 0x11,
            Reason::Timeout => 0x12,
            Reason::TooManySessions => 0x13,
            Reason::ShuttingDown => 0x14,
            Reason::Displaced => 0x15,
            Reason::NameInvalid => 0x20,
            Reason::MetadataInvalid => 0x21,
            Reason::TooLarge => 0x22,
            Reason::InsufficientSpace => 0x23,
            Reason::IdConflict => 0x24,
            Reason::IdOutOfWindow => 0x25,
            Reason::InProgress => 0x26,
            Reason::HashMismatch => 0x27,
            Reason::StagingFailed => 0x28,
            Reason::LandingFailed => 0x29,
            Reason::LandedRecordsFull => 0x2a,
        }
    }

    /// The reason for a wire code, or `None` for a code version 1 does not define.
    pub fn from_code(code: u8) -> Option<Reason> {
        Reason::ALL.into_iter().find(|r| r.code() == code)
    }

    /// The specification name, such as `MALFORMED_FRAME`.
    pub fn name(self) -> &'static str {
        match self {
            Reason::VersionUnsupported => "VERSION_UNSUPPORTED",
            Reason::AuthFailed => "AUTH_FAILED",
            Reason::ClockSkew => "CLOCK_SKEW",
            Reason::MalformedFrame => "MALFORMED_FRAME",
            Reason::UnexpectedFrame => "UNEXPECTED_FRAME",
            Reason::Timeout => "TIMEOUT",
            Reason::TooManySessions => "TOO_MANY_SESSIONS",
            Reason::ShuttingDown => "SHUTTING_DOWN",
            Reason::Displaced => "DISPLACED",
            Reason::NameInvalid => "NAME_INVALID",
            Reason::MetadataInvalid => "METADATA_INVALID",
            Reason::TooLarge => "TOO_LARGE",
            Reason::InsufficientSpace => "INSUFFICIENT_SPACE",
            Reason::IdConflict => "ID_CONFLICT",
            Reason::IdOutOfWindow => "ID_OUT_OF_WINDOW",
            Reason::InProgress => "IN_PROGRESS",
            Reason::HashMismatch => "HASH_MISMATCH",
            Reason::StagingFailed => "STAGING_FAILED",
            Reason::LandingFailed => "LANDING_FAILED",
            Reason::LandedRecordsFull => "LANDED_RECORDS_FULL",
        }
    }

    /// Whether a sender retries the message.
    pub fn retry(self) -> Retry {
        match self {
            Reason::Timeout
            | Reason::TooManySessions
            | Reason::ShuttingDown
            | Reason::InsufficientSpace
            | Reason::InProgress
            | Reason::StagingFailed
            | Reason::LandingFailed
            | Reason::LandedRecordsFull => Retry::Yes,
            Reason::HashMismatch => Retry::AfterResume,
            _ => Retry::No,
        }
    }
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A reason byte as received, which can hold a code version 1 does not define.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ReasonCode(pub u8);

impl ReasonCode {
    /// The defined reason, or `None` for an unknown code.
    pub fn known(self) -> Option<Reason> {
        Reason::from_code(self.0)
    }

    /// The sender's retry rule; an unknown code is not retried.
    pub fn retry(self) -> Retry {
        self.known().map_or(Retry::No, Reason::retry)
    }
}

impl From<Reason> for ReasonCode {
    fn from(reason: Reason) -> Self {
        ReasonCode(reason.code())
    }
}

impl fmt::Display for ReasonCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.known() {
            Some(reason) => f.write_str(reason.name()),
            None => write!(f, "unknown reason 0x{:02x}", self.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip_and_are_unique() {
        for reason in Reason::ALL {
            assert_eq!(Reason::from_code(reason.code()), Some(reason));
        }
        let mut codes: Vec<u8> = Reason::ALL.iter().map(|r| r.code()).collect();
        codes.dedup();
        assert_eq!(codes.len(), Reason::ALL.len());
    }

    #[test]
    fn an_unknown_code_is_not_retried() {
        assert_eq!(ReasonCode(0x7f).known(), None);
        assert_eq!(ReasonCode(0x7f).retry(), Retry::No);
        assert_eq!(ReasonCode(0x7f).to_string(), "unknown reason 0x7f");
    }

    #[test]
    fn retry_rules_match_the_reason_table() {
        let retried: Vec<&str> = Reason::ALL
            .iter()
            .filter(|r| r.retry() == Retry::Yes)
            .map(|r| r.name())
            .collect();
        assert_eq!(
            retried,
            [
                "TIMEOUT",
                "TOO_MANY_SESSIONS",
                "SHUTTING_DOWN",
                "INSUFFICIENT_SPACE",
                "IN_PROGRESS",
                "STAGING_FAILED",
                "LANDING_FAILED",
                "LANDED_RECORDS_FULL"
            ]
        );
        assert_eq!(Reason::HashMismatch.retry(), Retry::AfterResume);
    }
}
