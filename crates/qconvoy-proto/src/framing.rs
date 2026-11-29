//! The 2-byte length framing and the cleartext refusal.

use crate::limits::MAX_NOISE_MESSAGE;
use crate::reason::Reason;

/// What a frame's 2-byte length announces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Header {
    /// Length 0: one reason byte follows, unauthenticated.
    Refusal,
    /// A Noise message of this many bytes follows.
    Message(usize),
}

/// Reads a frame header.
pub fn header(bytes: [u8; 2]) -> Header {
    match u16::from_be_bytes(bytes) {
        0 => Header::Refusal,
        len => Header::Message(usize::from(len)),
    }
}

/// A Noise message longer than 65535 bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooLong;

/// The wire bytes of one Noise message: 2-byte length, then the message.
pub fn frame(message: &[u8]) -> Result<Vec<u8>, TooLong> {
    if message.is_empty() || message.len() > MAX_NOISE_MESSAGE {
        return Err(TooLong);
    }
    let len = u16::try_from(message.len()).map_err(|_| TooLong)?;
    let mut out = Vec::with_capacity(message.len().saturating_add(2));
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(message);
    Ok(out)
}

/// The wire bytes of a cleartext refusal.
pub fn refusal(reason: Reason) -> [u8; 3] {
    [0, 0, reason.code()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_and_refusals() {
        assert_eq!(header([0, 0]), Header::Refusal);
        assert_eq!(header([0xff, 0xff]), Header::Message(65_535));
        assert_eq!(refusal(Reason::AuthFailed), [0, 0, 0x02]);
        assert_eq!(frame(&[7]), Ok(vec![0, 1, 7]));
        assert_eq!(frame(&[]), Err(TooLong));
        assert_eq!(frame(&vec![0; 65_536]), Err(TooLong));
    }
}
