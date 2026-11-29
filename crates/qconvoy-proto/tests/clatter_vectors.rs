//! `vectors/v1.json` regenerated through clatter, a second Noise
//! implementation: handshake messages 1 to 3, the handshake hash and the
//! first `WELCOME` frame must match byte for byte.

#![allow(clippy::unwrap_used)]

use std::path::PathBuf;

use clatter::bytearray::ByteArray;
use clatter::crypto::{cipher::ChaChaPoly, dh::X25519, hash::Blake2s};
use clatter::handshakepattern::noise_xx_psk3;
use clatter::traits::{Dh, Handshaker};
use clatter::{KeyPair, NqHandshake};
use serde_json::Value;

type Xx = NqHandshake<X25519, ChaChaPoly, Blake2s>;

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

/// The message with its 2-byte length header.
fn wire(body: &[u8]) -> Vec<u8> {
    let mut w = u16::try_from(body.len()).unwrap().to_be_bytes().to_vec();
    w.extend_from_slice(body);
    w
}

#[test]
fn clatter_reproduces_the_v1_handshake_and_first_welcome() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../vectors/v1.json");
    let v: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let get = |p: &str| unhex(v.pointer(p).and_then(Value::as_str).unwrap());
    let pair = |p: &str| {
        let secret = <X25519 as Dh>::PrivateKey::from_slice(&get(p));
        KeyPair {
            public: X25519::pubkey(&secret),
            secret,
        }
    };
    let prologue = get("/preambles/prologue");
    let psk = get("/keys/psk");
    let keys = "/fixed_handshake_inputs";
    let mut s = Xx::new(
        noise_xx_psk3(),
        &prologue,
        true,
        Some(pair(&format!("{keys}/sender_static_private"))),
        Some(pair(&format!("{keys}/sender_ephemeral_private"))),
        None,
        None,
    )
    .unwrap();
    let mut r = Xx::new(
        noise_xx_psk3(),
        &prologue,
        false,
        Some(pair(&format!("{keys}/receiver_static_private"))),
        Some(pair(&format!("{keys}/receiver_ephemeral_private"))),
        None,
        None,
    )
    .unwrap();
    s.push_psk(&psk);
    r.push_psk(&psk);
    let (mut buf, mut out) = ([0u8; 256], [0u8; 256]);
    for n in 0..3 {
        let (tx, rx) = if n % 2 == 0 {
            (&mut s, &mut r)
        } else {
            (&mut r, &mut s)
        };
        let len = tx.write_message(&[], &mut buf).unwrap();
        let key = format!("/handshake/message{}", n + 1);
        assert_eq!(wire(&buf[..len]), get(&key), "{key}");
        assert_eq!(rx.read_message(&buf[..len], &mut out).unwrap(), 0);
    }
    let mut rt = r.finalize().unwrap();
    assert_eq!(
        rt.get_handshake_hash().as_slice(),
        get("/handshake/handshake_hash")
    );
    let welcome = &v["transport_frames"][0];
    assert_eq!(welcome["fields"]["type"], "WELCOME");
    assert_eq!(welcome["direction"], "receiver_to_sender");
    let len = rt
        .send(&unhex(welcome["plaintext"].as_str().unwrap()), &mut buf)
        .unwrap();
    assert_eq!(wire(&buf[..len]), unhex(welcome["wire"].as_str().unwrap()));
}
