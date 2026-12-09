//! The admission block: the sender's proof of the PSK in its first flight,
//! checked at accept before a handshake slot is taken.
//!
//! The block is a denial-of-service filter. The Noise handshake still
//! authenticates the session.

use std::fmt;

use zeroize::Zeroizing;

use crate::key::Psk;
use crate::preamble::{
    Preamble, VersionRange, parse_sender_preamble, receiver_preamble, refusing_preamble,
};
use crate::reason::Reason;

/// The sender's first flight: the 8-byte preamble, then the admission block
/// of time (8), nonce (8) and tag (16).
pub const FIRST_FLIGHT_LEN: usize = 40;

/// The first flight as bytes.
pub type FirstFlight = [u8; FIRST_FLIGHT_LEN];

/// A block's time may differ from the receiver's clock by at most this, in
/// milliseconds, either way.
pub const WINDOW_MS: u64 = 600_000;

/// The admission tag: the first 16 bytes of the keyed hash.
pub type Tag = [u8; 16];

const CONTEXT: &str = "qconvoy v1 admission";

/// The tag key, BLAKE3 `derive_key` of the PSK under the admission context;
/// zeroized on drop. `Debug` prints no key bytes.
pub struct AdmissionKey(Zeroizing<[u8; 32]>);

impl AdmissionKey {
    /// The admission key of `psk`.
    pub fn new(psk: &Psk) -> AdmissionKey {
        AdmissionKey(Zeroizing::new(blake3::derive_key(CONTEXT, psk.as_bytes())))
    }

    /// The tag over `preamble`, `time_ms` and `nonce`.
    pub fn tag(&self, preamble: &Preamble, time_ms: u64, nonce: &[u8; 8]) -> Tag {
        let mut hasher = blake3::Hasher::new_keyed(&self.0);
        hasher.update(preamble);
        hasher.update(&time_ms.to_be_bytes());
        hasher.update(nonce);
        let mut tag = [0u8; 16];
        hasher.finalize_xof().fill(&mut tag);
        tag
    }

    /// The first flight for `preamble` at `time_ms`. `nonce` must come from a
    /// cryptographically secure generator.
    pub fn first_flight(&self, preamble: &Preamble, time_ms: u64, nonce: &[u8; 8]) -> FirstFlight {
        let tag = self.tag(preamble, time_ms, nonce);
        let mut flight = [0u8; FIRST_FLIGHT_LEN];
        let parts: [&[u8]; 4] = [preamble, &time_ms.to_be_bytes(), nonce, &tag];
        let mut at = 0usize;
        for part in parts {
            let end = at.saturating_add(part.len());
            if let Some(dst) = flight.get_mut(at..end) {
                dst.copy_from_slice(part);
            }
            at = end;
        }
        flight
    }

    /// Checks a first flight against the receiver's clock `now_ms` and its
    /// versions `ours`: preamble, version overlap, tag, then time. The replay
    /// check is the caller's, on [`Admitted::tag`].
    pub fn check(
        &self,
        flight: &FirstFlight,
        now_ms: u64,
        ours: VersionRange,
    ) -> Result<Admitted, NotAdmitted> {
        let (preamble, block) = flight
            .split_first_chunk::<8>()
            .ok_or(NotAdmitted::Malformed)?;
        let sender = parse_sender_preamble(preamble).map_err(|_| NotAdmitted::Malformed)?;
        let (reply, selected) = receiver_preamble(sender, ours);
        if selected.is_none() {
            return Err(NotAdmitted::VersionUnsupported(reply));
        }
        let (time, rest) = block
            .split_first_chunk::<8>()
            .ok_or(NotAdmitted::Malformed)?;
        let (nonce, tag) = rest
            .split_first_chunk::<8>()
            .ok_or(NotAdmitted::Malformed)?;
        let tag: &Tag = tag.try_into().map_err(|_| NotAdmitted::Malformed)?;
        let time_ms = u64::from_be_bytes(*time);
        if !same_tag(&self.tag(preamble, time_ms, nonce), tag) {
            return Err(NotAdmitted::WrongKey);
        }
        if time_ms.abs_diff(now_ms) > WINDOW_MS {
            return Err(NotAdmitted::ClockSkew);
        }
        Ok(Admitted {
            preamble: *preamble,
            time_ms,
            tag: *tag,
        })
    }
}

impl fmt::Debug for AdmissionKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AdmissionKey")
    }
}

/// Compares two tags in time independent of where they differ.
fn same_tag(a: &Tag, b: &Tag) -> bool {
    constant_time_eq::constant_time_eq_16(a, b)
}

/// A first flight whose block verified.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Admitted {
    /// The sender preamble, for the session.
    pub preamble: Preamble,
    /// The block's time, milliseconds since the Unix epoch.
    pub time_ms: u64,
    /// The tag, for the replay check.
    pub tag: Tag,
}

/// Why a first flight is not admitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotAdmitted {
    /// Wrong magic or an inverted version range: close with no reply.
    Malformed,
    /// No common version; carries the refusing receiver preamble.
    VersionUnsupported(Preamble),
    /// The tag does not verify under this receiver's key: `AUTH_FAILED`.
    WrongKey,
    /// The tag verifies and the time is outside [`WINDOW_MS`]: `CLOCK_SKEW`.
    ClockSkew,
}

impl NotAdmitted {
    /// The receiver preamble to send before closing, if any.
    pub fn reply(self, ours: VersionRange) -> Option<Preamble> {
        match self {
            NotAdmitted::Malformed => None,
            NotAdmitted::VersionUnsupported(reply) => Some(reply),
            NotAdmitted::WrongKey => Some(refusing_preamble(Reason::AuthFailed, ours)),
            NotAdmitted::ClockSkew => Some(refusing_preamble(Reason::ClockSkew, ours)),
        }
    }

    /// The cause as a log line names it.
    pub fn cause(self) -> &'static str {
        match self {
            NotAdmitted::Malformed => "malformed preamble",
            NotAdmitted::VersionUnsupported(_) => "no common version",
            NotAdmitted::WrongKey => "AUTH_FAILED",
            NotAdmitted::ClockSkew => "CLOCK_SKEW",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preamble::{SUPPORTED, sender_preamble};

    const NOW: u64 = 1_795_824_000_000;
    const NONCE: [u8; 8] = [1, 2, 3, 4, 5, 6, 7, 8];

    fn key(n: u8) -> AdmissionKey {
        AdmissionKey::new(&Psk::from_bytes([n; 32]))
    }

    fn flight_at(time: u64) -> FirstFlight {
        key(1).first_flight(&sender_preamble(SUPPORTED), time, &NONCE)
    }

    #[test]
    fn the_flight_is_the_preamble_time_nonce_and_keyed_hash_prefix() {
        let f = flight_at(NOW);
        let pre = sender_preamble(SUPPORTED);
        assert_eq!(&f[..8], &pre);
        assert_eq!(&f[8..16], &NOW.to_be_bytes());
        assert_eq!(&f[16..24], &NONCE);
        let k = blake3::derive_key("qconvoy v1 admission", &[1; 32]);
        let mut input = pre.to_vec();
        input.extend_from_slice(&NOW.to_be_bytes());
        input.extend_from_slice(&NONCE);
        assert_eq!(&f[24..], &blake3::keyed_hash(&k, &input).as_bytes()[..16]);
        let fp = blake3::derive_key("qconvoy v1 key fingerprint", &[1; 32]);
        assert_ne!(k, fp, "separate from the fingerprint key");
    }

    #[test]
    fn a_time_at_either_edge_of_the_window_is_admitted_and_one_ms_past_is_skew() {
        for time in [NOW - WINDOW_MS, NOW, NOW + WINDOW_MS] {
            let got = key(1).check(&flight_at(time), NOW, SUPPORTED).unwrap();
            assert_eq!(got.time_ms, time);
            assert_eq!(got.preamble, sender_preamble(SUPPORTED));
        }
        for time in [NOW - WINDOW_MS - 1, NOW + WINDOW_MS + 1, 0, u64::MAX] {
            let got = key(1).check(&flight_at(time), NOW, SUPPORTED);
            assert_eq!(got, Err(NotAdmitted::ClockSkew), "{time}");
        }
    }

    #[test]
    fn a_wrong_key_or_any_flipped_bit_is_auth_failed() {
        let f = flight_at(NOW);
        assert_eq!(key(2).check(&f, NOW, SUPPORTED), Err(NotAdmitted::WrongKey));
        for byte in 8..FIRST_FLIGHT_LEN {
            let mut bad = f;
            bad[byte] ^= 0x01;
            assert_eq!(
                key(1).check(&bad, NOW, SUPPORTED),
                Err(NotAdmitted::WrongKey),
                "byte {byte}"
            );
        }
        // The tag covers the reserved preamble bytes.
        let mut bad = f;
        bad[6] = 1;
        assert_eq!(
            key(1).check(&bad, NOW, SUPPORTED),
            Err(NotAdmitted::WrongKey)
        );
    }

    #[test]
    fn a_wrong_key_out_of_the_window_is_auth_failed_not_skew() {
        let f = flight_at(NOW + 2 * WINDOW_MS);
        assert_eq!(key(2).check(&f, NOW, SUPPORTED), Err(NotAdmitted::WrongKey));
    }

    #[test]
    fn the_preamble_and_version_are_checked_before_the_tag() {
        let mut f = flight_at(NOW);
        f[0] = b'X';
        assert_eq!(
            key(1).check(&f, NOW, SUPPORTED),
            Err(NotAdmitted::Malformed)
        );
        let other = VersionRange {
            lowest: 2,
            highest: 3,
        };
        let f = key(2).first_flight(&sender_preamble(other), NOW, &NONCE);
        let got = key(1).check(&f, NOW, SUPPORTED).unwrap_err();
        assert_eq!(
            got.reply(SUPPORTED),
            Some(receiver_preamble(other, SUPPORTED).0)
        );
    }

    #[test]
    fn refusals_reply_with_a_refusing_receiver_preamble() {
        assert_eq!(NotAdmitted::Malformed.reply(SUPPORTED), None);
        assert_eq!(
            NotAdmitted::WrongKey.reply(SUPPORTED),
            Some([0x51, 0x43, 0x56, 0x59, 0, 0x02, 1, 1])
        );
        assert_eq!(
            NotAdmitted::ClockSkew.reply(SUPPORTED),
            Some([0x51, 0x43, 0x56, 0x59, 0, 0x03, 1, 1])
        );
    }

    #[test]
    fn same_tag_compares_every_byte() {
        let a = [7u8; 16];
        let mut b = a;
        assert!(same_tag(&a, &b));
        b[15] ^= 0x80;
        assert!(!same_tag(&a, &b));
    }
}
