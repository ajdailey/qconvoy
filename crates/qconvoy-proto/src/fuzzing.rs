//! Fuzz target bodies, shared by the cargo-fuzz harnesses in `fuzz/` and the
//! test that replays `fuzz/regressions/`. Each body panics when an invariant
//! of its parser fails.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a fuzz target reports a failed invariant by panicking"
)]

use crate::admission::{AdmissionKey, FIRST_FLIGHT_LEN, WINDOW_MS};
use crate::frame::Frame;
use crate::key::Psk;
use crate::limits::MAX_NAME;
use crate::names::{candidate, landed_name};
use crate::preamble::{SUPPORTED, parse_receiver_preamble, parse_sender_preamble};

/// `Frame::decode`; a decoded frame encodes and decodes back to itself.
pub fn frame(data: &[u8]) {
    if let Ok(frame) = Frame::decode(data) {
        let wire = frame.encode().expect("a decoded frame encodes");
        assert_eq!(Frame::decode(&wire), Ok(frame));
    }
}

/// Both preamble parsers on the first 8 bytes.
pub fn preamble(data: &[u8]) {
    if let Some(bytes) = data.first_chunk::<8>() {
        let _ = parse_sender_preamble(bytes);
        let _ = parse_receiver_preamble(bytes, SUPPORTED);
    }
}

/// `AdmissionKey::check` on the first 40 bytes; an admitted flight is the
/// one `first_flight` builds from its fields.
pub fn admission(data: &[u8]) {
    let Some(flight) = data.first_chunk::<FIRST_FLIGHT_LEN>() else {
        return;
    };
    let key = AdmissionKey::new(&Psk::from_bytes([7; 32]));
    let now = 1_795_824_000_000;
    match key.check(flight, now, SUPPORTED) {
        Ok(a) => {
            let nonce: [u8; 8] = flight.get(16..24).unwrap().try_into().unwrap();
            assert_eq!(&key.first_flight(&a.preamble, a.time_ms, &nonce), flight);
            assert!(a.time_ms.abs_diff(now) <= WINDOW_MS);
        }
        Err(e) => {
            let _ = e.reply(SUPPORTED);
        }
    }
}

/// `Psk::parse`; parsed key text writes back as text that parses to the same key.
pub fn key_text(data: &[u8]) {
    if let Ok(text) = std::str::from_utf8(data)
        && let Ok(psk) = Psk::parse(text)
    {
        assert_eq!(Psk::parse(&psk.to_key_text()), Ok(psk.clone()));
        assert_eq!(Psk::parse(&psk.to_key_line()), Ok(psk));
    }
}

/// `landed_name` and `candidate` on an offered name within the 255 bytes
/// `Frame::decode` allows: every name produced is one the mapping accepts
/// unchanged.
pub fn names(data: &[u8]) {
    let (n, offered) = match data.split_first() {
        Some((n, rest)) if rest.len() <= MAX_NAME => (u64::from(*n), rest),
        _ => return,
    };
    let Ok(landed) = landed_name(offered) else {
        return;
    };
    check_landed(&landed);
    check_landed(&candidate(&landed, n));
}

fn check_landed(name: &str) {
    assert!(name.len() <= MAX_NAME, "{name:?} is over {MAX_NAME} bytes");
    assert_eq!(
        landed_name(name.as_bytes()).as_deref(),
        Ok(name),
        "the mapping changes {name:?}"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The inputs under `fuzz/regressions/<target>/`.
    fn regressions(target: &str) -> Vec<Vec<u8>> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fuzz/regressions")
            .join(target);
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        entries
            .map(|e| std::fs::read(e.unwrap().path()).unwrap())
            .collect()
    }

    #[test]
    fn the_fuzz_regressions_replay() {
        for (target, body) in [
            ("frame", frame as fn(&[u8])),
            ("preamble", preamble),
            ("admission", admission),
            ("key_text", key_text),
            ("names", names),
        ] {
            for input in regressions(target) {
                body(&input);
            }
        }
    }

    #[test]
    fn the_bodies_accept_valid_input() {
        let psk = Psk::from_bytes([7; 32]);
        key_text(psk.to_key_line().as_bytes());
        names(b"\x03report.txt");
        frame(&Frame::Close.encode().unwrap());
        preamble(&crate::preamble::sender_preamble(SUPPORTED));
        let key = AdmissionKey::new(&Psk::from_bytes([7; 32]));
        let pre = crate::preamble::sender_preamble(SUPPORTED);
        admission(&key.first_flight(&pre, 1_795_824_000_000, &[1; 8]));
    }
}
