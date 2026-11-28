//! The cleartext preamble exchange, version selection and the prologue.

use crate::reason::{Reason, ReasonCode};

/// The preamble magic, `QCVY`.
pub const MAGIC: [u8; 4] = *b"QCVY";

/// A preamble is 8 bytes.
pub type Preamble = [u8; 8];

/// An inclusive range of protocol versions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VersionRange {
    /// Lowest version.
    pub lowest: u8,
    /// Highest version.
    pub highest: u8,
}

/// The versions this crate implements.
pub const SUPPORTED: VersionRange = VersionRange {
    lowest: 1,
    highest: 1,
};

impl VersionRange {
    /// The highest version both ranges contain.
    pub fn select(self, other: VersionRange) -> Option<u8> {
        let high = self.highest.min(other.highest);
        (high >= self.lowest.max(other.lowest)).then_some(high)
    }
}

/// The sender preamble for `versions`.
pub fn sender_preamble(versions: VersionRange) -> Preamble {
    [
        MAGIC[0],
        MAGIC[1],
        MAGIC[2],
        MAGIC[3],
        versions.lowest,
        versions.highest,
        0,
        0,
    ]
}

/// A sender preamble that gets no reply: the listener closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SenderPreambleError {
    /// The first 4 bytes are not `QCVY`.
    WrongMagic,
    /// The lowest version is above the highest.
    InvertedRange,
}

/// Parses a sender preamble; the reserved bytes are ignored.
pub fn parse_sender_preamble(bytes: &Preamble) -> Result<VersionRange, SenderPreambleError> {
    if bytes[..4] != MAGIC {
        return Err(SenderPreambleError::WrongMagic);
    }
    let range = VersionRange {
        lowest: bytes[4],
        highest: bytes[5],
    };
    if range.lowest > range.highest {
        return Err(SenderPreambleError::InvertedRange);
    }
    Ok(range)
}

/// The listener preamble answering `sender`: the selected version, or version 0
/// with `VERSION_UNSUPPORTED`.
pub fn listener_preamble(sender: VersionRange, ours: VersionRange) -> (Preamble, Option<u8>) {
    let selected = sender.select(ours);
    let reason = match selected {
        Some(_) => 0,
        None => Reason::VersionUnsupported.code(),
    };
    let bytes = [
        MAGIC[0],
        MAGIC[1],
        MAGIC[2],
        MAGIC[3],
        selected.unwrap_or(0),
        reason,
        ours.lowest,
        ours.highest,
    ];
    (bytes, selected)
}

/// A listener preamble the sender cannot continue from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListenerPreambleError {
    /// The first 4 bytes are not `QCVY`.
    WrongMagic,
    /// The listener refused; reports both ranges.
    Refused {
        /// Reason byte from the preamble.
        reason: ReasonCode,
        /// The listener's range.
        listener: VersionRange,
        /// The sender's range.
        sender: VersionRange,
    },
    /// The listener selected a version the sender did not offer.
    BadSelection(u8),
}

/// Parses the listener preamble and returns the selected version.
pub fn parse_listener_preamble(
    bytes: &Preamble,
    ours: VersionRange,
) -> Result<u8, ListenerPreambleError> {
    if bytes[..4] != MAGIC {
        return Err(ListenerPreambleError::WrongMagic);
    }
    let selected = bytes[4];
    if selected == 0 {
        return Err(ListenerPreambleError::Refused {
            reason: ReasonCode(bytes[5]),
            listener: VersionRange {
                lowest: bytes[6],
                highest: bytes[7],
            },
            sender: ours,
        });
    }
    if selected < ours.lowest || selected > ours.highest {
        return Err(ListenerPreambleError::BadSelection(selected));
    }
    Ok(selected)
}

/// The Noise prologue: the sender preamble followed by the listener preamble.
pub fn prologue(sender: &Preamble, listener: &Preamble) -> [u8; 16] {
    let mut p = [0u8; 16];
    p[..8].copy_from_slice(sender);
    p[8..].copy_from_slice(listener);
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(lowest: u8, highest: u8) -> VersionRange {
        VersionRange { lowest, highest }
    }

    #[test]
    fn the_highest_common_version_is_selected() {
        assert_eq!(range(1, 3).select(range(2, 5)), Some(3));
        assert_eq!(range(1, 1).select(range(1, 1)), Some(1));
        assert_eq!(range(2, 3).select(range(1, 1)), None);
    }

    #[test]
    fn preambles_round_trip() {
        let s = sender_preamble(SUPPORTED);
        assert_eq!(s, [0x51, 0x43, 0x56, 0x59, 1, 1, 0, 0]);
        let mut reserved = s;
        reserved[6] = 0xff;
        assert_eq!(parse_sender_preamble(&reserved), Ok(SUPPORTED));
        let (l, selected) = listener_preamble(SUPPORTED, SUPPORTED);
        assert_eq!(selected, Some(1));
        assert_eq!(l, [0x51, 0x43, 0x56, 0x59, 1, 0, 1, 1]);
        assert_eq!(parse_listener_preamble(&l, SUPPORTED), Ok(1));
        assert_eq!(&prologue(&s, &l)[..8], &s);
    }

    #[test]
    fn no_overlap_is_refused_with_both_ranges() {
        let (l, selected) = listener_preamble(range(2, 3), SUPPORTED);
        assert_eq!(selected, None);
        assert_eq!(l, [0x51, 0x43, 0x56, 0x59, 0, 0x01, 1, 1]);
        assert_eq!(
            parse_listener_preamble(&l, range(2, 3)),
            Err(ListenerPreambleError::Refused {
                reason: Reason::VersionUnsupported.into(),
                listener: SUPPORTED,
                sender: range(2, 3),
            })
        );
    }

    #[test]
    fn bad_preambles_are_rejected() {
        assert_eq!(
            parse_sender_preamble(b"QCVZ\x01\x01\0\0"),
            Err(SenderPreambleError::WrongMagic)
        );
        assert_eq!(
            parse_sender_preamble(b"QCVY\x02\x01\0\0"),
            Err(SenderPreambleError::InvertedRange)
        );
        assert_eq!(
            parse_listener_preamble(b"XCVY\x01\0\x01\x01", SUPPORTED),
            Err(ListenerPreambleError::WrongMagic)
        );
        assert_eq!(
            parse_listener_preamble(b"QCVY\x02\0\x01\x02", SUPPORTED),
            Err(ListenerPreambleError::BadSelection(2))
        );
    }
}
