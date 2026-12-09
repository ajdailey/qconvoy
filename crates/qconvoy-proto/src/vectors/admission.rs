//! The `admission` group of `vectors/v1.json` and its replay check.

use std::collections::HashSet;

use serde_json::{Value, json};

use super::NOW;
use super::describe::{hex, unhex};
use crate::admission::{AdmissionKey, FirstFlight, NotAdmitted, Tag, WINDOW_MS};
use crate::key::Psk;
use crate::preamble::{SUPPORTED, refusing_preamble, sender_preamble};
use crate::reason::Reason;

const NONCE: [u8; 8] = [0xc0, 0xc1, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7];

fn flight(psk: &Psk, time: u64) -> FirstFlight {
    AdmissionKey::new(psk).first_flight(&sender_preamble(SUPPORTED), time, &NONCE)
}

pub fn group(psk: &Psk, wrong_psk: &Psk) -> Value {
    let accepted = flight(psk, NOW);
    let mut flipped = accepted;
    flipped[39] ^= 0x01;
    let refused = |r: Reason| hex(&refusing_preamble(r, SUPPORTED));
    let admitted = |case: &str, f: &FirstFlight| json!({"case": case, "first_flight": hex(f), "expected": "admitted"});
    let refusal = |case: &str, f: &FirstFlight, r: Reason| json!({"case": case, "first_flight": hex(f), "receiver_reply": refused(r), "then": "close"});
    let cases = json!([
        admitted("block at the receiver clock", &accepted),
        admitted(
            "time at the window's lower edge",
            &flight(psk, NOW - WINDOW_MS)
        ),
        admitted(
            "time at the window's upper edge",
            &flight(psk, NOW + WINDOW_MS)
        ),
        refusal(
            "time 1 ms before the window",
            &flight(psk, NOW - WINDOW_MS - 1),
            Reason::ClockSkew
        ),
        refusal(
            "time 1 ms after the window",
            &flight(psk, NOW + WINDOW_MS + 1),
            Reason::ClockSkew
        ),
        refusal(
            "block under a wrong PSK",
            &flight(wrong_psk, NOW),
            Reason::AuthFailed
        ),
        refusal("last tag byte xor 01", &flipped, Reason::AuthFailed),
        refusal(
            "the first case again: a replay",
            &accepted,
            Reason::AuthFailed
        ),
    ]);
    json!({
        "context": "qconvoy v1 admission",
        "admission_key": hex(&blake3::derive_key("qconvoy v1 admission", psk.as_bytes())),
        "wrong_psk": hex(wrong_psk.as_bytes()),
        "receiver_clock_ms": NOW,
        "window_ms": WINDOW_MS,
        "time_ms": NOW,
        "nonce": hex(&NONCE),
        "tag": hex(&accepted[24..]),
        "first_flight": hex(&accepted),
        "cases": cases,
    })
}

/// Replays the cases in order against one receiver clock and one replay set.
pub fn replay(v: &Value, psk: &Psk) {
    let key = AdmissionKey::new(psk);
    let flight: FirstFlight = unhex(v["first_flight"].as_str().unwrap())
        .try_into()
        .unwrap();
    let input = &flight[..24];
    assert_eq!(&input[..8], &sender_preamble(SUPPORTED));
    let k = blake3::derive_key(v["context"].as_str().unwrap(), psk.as_bytes());
    assert_eq!(hex(&k), v["admission_key"]);
    assert_eq!(
        hex(&blake3::keyed_hash(&k, input).as_bytes()[..16]),
        v["tag"]
    );
    let now = v["receiver_clock_ms"].as_u64().unwrap();
    let mut seen: HashSet<Tag> = HashSet::new();
    for c in v["cases"].as_array().unwrap() {
        let f: FirstFlight = unhex(c["first_flight"].as_str().unwrap())
            .try_into()
            .unwrap();
        let reply = match key.check(&f, now, SUPPORTED) {
            Ok(a) if seen.insert(a.tag) => None,
            Ok(_) => NotAdmitted::WrongKey.reply(SUPPORTED),
            Err(e) => e.reply(SUPPORTED),
        };
        match reply {
            None => assert_eq!(c["expected"], "admitted", "{}", c["case"]),
            Some(r) => assert_eq!(hex(&r), c["receiver_reply"], "{}", c["case"]),
        }
    }
}
