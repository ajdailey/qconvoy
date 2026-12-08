//! Fuzz target bodies, shared by the cargo-fuzz harnesses in `fuzz/` and the
//! test that replays `fuzz/regressions/`. Each body panics when an invariant
//! of its parser fails.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a fuzz target reports a failed invariant by panicking"
)]

use crate::config::Config;
use crate::records::entry;
use crate::records::scan::{Found, scan};
use crate::records::{decode, encode};

/// The record parser, on `data` and on `data` with the check line a writer
/// appends, so the field parser past the check is reached. A parsed record
/// encodes and parses back to its fields.
pub fn record(data: &[u8]) {
    let _ = decode(data);
    let mut signed = data.to_vec();
    signed.extend_from_slice(format!("check={}\n", blake3::hash(data).to_hex()).as_bytes());
    if let Some(fields) = decode(&signed) {
        let pairs: Vec<(&str, String)> = fields
            .iter()
            .map(|(k, v)| (k.as_str(), v.clone()))
            .collect();
        let kind = std::str::from_utf8(data)
            .ok()
            .and_then(|t| t.lines().next())
            .and_then(|l| l.split_once(' '))
            .map_or("", |(_, kind)| kind);
        let again = decode(&encode(kind, &pairs));
        assert_eq!(again.as_ref(), Some(&fields));
    }
}

/// The landed-log scan over `data`: it reads all of `data`, and each entry
/// it finds encodes back to the bytes it was read from.
pub fn landed_log(data: &[u8]) {
    let mut found: Vec<Found> = Vec::new();
    let out = scan(data, &mut |f| {
        found.push(f);
        Ok(())
    })
    .unwrap();
    assert_eq!(out.len, data.len() as u64);
    assert!(out.valid_end <= out.len);
    for f in found {
        let start = f.offset as usize;
        let bytes = data.get(start..start + usize::from(f.len));
        assert_eq!(entry::encode(&f.entry, &f.hash).as_deref(), bytes);
    }
}

/// The settings file parser; a parsed file saves as text that parses back to
/// the same settings.
pub fn settings(data: &[u8]) {
    if let Ok(text) = std::str::from_utf8(data)
        && let Ok(config) = toml::from_str::<Config>(text)
    {
        let saved = toml::to_string(&config).expect("parsed settings serialize");
        assert_eq!(toml::from_str::<Config>(&saved).ok(), Some(config));
    }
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
            ("record", record as fn(&[u8])),
            ("landed_log", landed_log),
            ("settings", settings),
        ] {
            for input in regressions(target) {
                body(&input);
            }
        }
    }

    #[test]
    fn the_bodies_accept_valid_input() {
        record(&encode(
            "landed",
            &[("id", "x".into()), ("size", "1".into())],
        ));
        settings(b"[receive]\nsessions = 4\n");
        let e = crate::records::LandedEntry {
            id: qconvoy_proto::id::MessageId([7; 16]),
            size: 1,
            landed_name: "a".into(),
            landed_ms: 2,
        };
        let mut log = entry::encode(&e, &[3; 32]).unwrap();
        log.push(0);
        log.extend(entry::encode(&e, &[4; 32]).unwrap());
        landed_log(&log);
    }
}
