//! Pre-shared key, key text and fingerprint.

use std::fmt;

use zeroize::{Zeroize, Zeroizing};

const PREFIX: &str = "qconvoy-key-v1:";
/// Key text without a line ending: the prefix and 64 digits.
const KEY_TEXT_LEN: usize = 79;
const FINGERPRINT_CONTEXT: &str = "qconvoy v1 key fingerprint";

/// The 32-byte pre-shared key. `Debug` prints the fingerprint, never the key.
/// Every copy is zeroized on drop.
#[derive(Clone, PartialEq, Eq)]
pub struct Psk([u8; 32]);

impl Drop for Psk {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

/// Key text that does not parse. Carries no part of the input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyTextError;

impl fmt::Display for KeyTextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "key text is not `{PREFIX}` followed by 64 hexadecimal digits"
        )
    }
}

impl std::error::Error for KeyTextError {}

impl Psk {
    /// A key from its bytes, which must come from a cryptographically secure generator.
    pub fn from_bytes(bytes: [u8; 32]) -> Psk {
        Psk(bytes)
    }

    /// The key bytes.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Parses key text: surrounding ASCII whitespace trimmed, digits in either case.
    pub fn parse(text: &str) -> Result<Psk, KeyTextError> {
        let hex = text
            .trim_ascii()
            .strip_prefix(PREFIX)
            .filter(|h| h.len() == 64)
            .ok_or(KeyTextError)?;
        // Filled in place, so no copy of the key outlives the parse.
        let mut psk = Psk([0u8; 32]);
        for (out, pair) in psk.0.iter_mut().zip(hex.as_bytes().chunks_exact(2)) {
            let [high, low] = pair else {
                return Err(KeyTextError);
            };
            *out = (hex_digit(*high)? << 4) | hex_digit(*low)?;
        }
        Ok(psk)
    }

    /// Key text with lowercase digits and no line ending, for display;
    /// zeroized on drop.
    pub fn to_key_text(&self) -> Zeroizing<String> {
        self.key_text("")
    }

    /// Key text as a writer emits it to a file or a clipboard: [`Self::to_key_text`]
    /// followed by exactly one LF.
    pub fn to_key_line(&self) -> Zeroizing<String> {
        self.key_text("\n")
    }

    // Sized up front: a reallocation would leave a copy of the text behind.
    fn key_text(&self, end: &str) -> Zeroizing<String> {
        const DIGITS: &str = "0123456789abcdef";
        let mut text = Zeroizing::new(String::with_capacity(
            KEY_TEXT_LEN.saturating_add(end.len()),
        ));
        text.push_str(PREFIX);
        for byte in self.0 {
            for nibble in [byte >> 4, byte & 0x0f] {
                text.extend(DIGITS.chars().nth(usize::from(nibble)));
            }
        }
        text.push_str(end);
        text
    }

    /// The fingerprint operators compare between the two ends.
    pub fn fingerprint(&self) -> Fingerprint {
        let derived = blake3::derive_key(FINGERPRINT_CONTEXT, &self.0);
        let mut fp = [0u8; 8];
        fp.copy_from_slice(&derived[..8]);
        Fingerprint(fp)
    }
}

impl fmt::Debug for Psk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Psk({})", self.fingerprint())
    }
}

fn hex_digit(c: u8) -> Result<u8, KeyTextError> {
    match c {
        b'0'..=b'9' | b'a'..=b'f' | b'A'..=b'F' => char::from(c)
            .to_digit(16)
            .and_then(|d| u8::try_from(d).ok())
            .ok_or(KeyTextError),
        _ => Err(KeyTextError),
    }
}

/// The first 8 bytes of the key's BLAKE3 derived key; displays as `1A2B-3C4D-5E6F-7081`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fingerprint(pub [u8; 8]);

impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, pair) in self.0.chunks_exact(2).enumerate() {
            if i > 0 {
                f.write_str("-")?;
            }
            for byte in pair {
                write!(f, "{byte:02X}")?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> Psk {
        let mut bytes = [0u8; 32];
        bytes.iter_mut().enumerate().for_each(|(i, b)| *b = i as u8);
        Psk::from_bytes(bytes)
    }

    #[test]
    fn key_text_round_trips_with_whitespace_and_either_case() {
        let text = key().to_key_text();
        assert_eq!(
            text.as_str(),
            "qconvoy-key-v1:000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f"
        );
        assert_eq!(Psk::parse(&text), Ok(key()));
        assert_eq!(key().to_key_line().as_str(), format!("{}\n", text.as_str()));
        assert_eq!(Psk::parse(&key().to_key_line()), Ok(key()));
        assert_eq!(
            Psk::parse(&format!(
                " \t{}\r\n",
                text.to_uppercase().replace("QCONVOY-KEY-V1:", PREFIX)
            )),
            Ok(key())
        );
    }

    #[test]
    fn malformed_key_text_is_rejected_without_the_input() {
        let good = key().to_key_text();
        let good = good.as_str();
        for bad in [
            String::new(),
            good[..good.len() - 1].to_string(),
            format!("{good}0"),
            good.replace("qconvoy-key-v1:", "QCONVOY-KEY-V1:"),
            good.replace("0a", "0g"),
            format!("x{good}"),
        ] {
            let err = Psk::parse(&bad).unwrap_err();
            assert!(!err.to_string().contains("0001020304"));
        }
    }

    #[test]
    fn the_fingerprint_is_blake3_derive_key_in_groups_of_four() {
        let expected = blake3::derive_key("qconvoy v1 key fingerprint", key().as_bytes());
        let fp = key().fingerprint();
        assert_eq!(fp.0, expected[..8]);
        let shown = fp.to_string();
        assert_eq!(shown.len(), 19);
        assert!(shown.split('-').all(|g| g.len() == 4));
        assert_eq!(format!("{:?}", key()), format!("Psk({shown})"));
    }
}
