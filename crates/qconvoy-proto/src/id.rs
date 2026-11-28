//! Message ids: UUIDv7 (RFC 9562) minted by the sender.

use std::fmt;

use crate::limits::{ID_WINDOW_FUTURE_MS, ID_WINDOW_PAST_MS};
use crate::reason::Reason;

/// A 16-byte message id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MessageId(pub [u8; 16]);

impl MessageId {
    /// A UUIDv7 from a Unix time in milliseconds and 74 random bits taken from `random`.
    ///
    /// Bits of `random` that the version and variant fields replace are ignored. A
    /// time above 48 bits is truncated.
    pub fn new_v7(unix_ms: u64, random: [u8; 10]) -> MessageId {
        let mut b = [0u8; 16];
        b[..6].copy_from_slice(&unix_ms.to_be_bytes()[2..]);
        b[6] = 0x70 | (random[0] & 0x0f);
        b[7] = random[1];
        b[8] = 0x80 | (random[2] & 0x3f);
        b[9..].copy_from_slice(&random[3..]);
        MessageId(b)
    }

    /// True for version 7 with variant `10`.
    pub fn is_v7(&self) -> bool {
        self.0[6] >> 4 == 7 && self.0[8] >> 6 == 0b10
    }

    /// The 48-bit timestamp in milliseconds since the Unix epoch.
    pub fn unix_ms(&self) -> u64 {
        let mut be = [0u8; 8];
        be[2..].copy_from_slice(&self.0[..6]);
        u64::from_be_bytes(be)
    }

    /// The receiver's id checks at `OFFER`: `METADATA_INVALID` for a non-v7 id,
    /// `ID_OUT_OF_WINDOW` for a timestamp more than 7 days before `now_unix_ms`
    /// or more than 24 hours after it.
    pub fn check(&self, now_unix_ms: u64) -> Result<(), Reason> {
        if !self.is_v7() {
            return Err(Reason::MetadataInvalid);
        }
        let ts = self.unix_ms();
        if now_unix_ms.saturating_sub(ts) > ID_WINDOW_PAST_MS
            || ts.saturating_sub(now_unix_ms) > ID_WINDOW_FUTURE_MS
        {
            return Err(Reason::IdOutOfWindow);
        }
        Ok(())
    }
}

impl fmt::Display for MessageId {
    /// The hyphenated lowercase UUID form.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, byte) in self.0.iter().enumerate() {
            if matches!(i, 4 | 6 | 8 | 10) {
                f.write_str("-")?;
            }
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_764_288_000_000;

    #[test]
    fn a_minted_id_is_v7_and_carries_its_time() {
        let id = MessageId::new_v7(NOW, [0xff; 10]);
        assert!(id.is_v7());
        assert_eq!(id.unix_ms(), NOW);
        assert_eq!(id.check(NOW), Ok(()));
        assert_eq!(
            MessageId::new_v7(0x0123_4567_89ab, [0; 10]).to_string(),
            "01234567-89ab-7000-8000-000000000000"
        );
    }

    #[test]
    fn the_window_is_7_days_back_and_24_hours_ahead() {
        let at = |ms| MessageId::new_v7(ms, [0; 10]);
        assert_eq!(at(NOW - ID_WINDOW_PAST_MS).check(NOW), Ok(()));
        assert_eq!(
            at(NOW - ID_WINDOW_PAST_MS - 1).check(NOW),
            Err(Reason::IdOutOfWindow)
        );
        assert_eq!(at(NOW + ID_WINDOW_FUTURE_MS).check(NOW), Ok(()));
        assert_eq!(
            at(NOW + ID_WINDOW_FUTURE_MS + 1).check(NOW),
            Err(Reason::IdOutOfWindow)
        );
    }

    #[test]
    fn a_wrong_version_or_variant_is_metadata_invalid() {
        let mut id = MessageId::new_v7(NOW, [0; 10]);
        id.0[6] = 0x40;
        assert_eq!(id.check(NOW), Err(Reason::MetadataInvalid));
        let mut id = MessageId::new_v7(NOW, [0; 10]);
        id.0[8] = 0xc0;
        assert_eq!(id.check(NOW), Err(Reason::MetadataInvalid));
    }
}
