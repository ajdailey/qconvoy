//! The public cacophony vector for `Noise_XXpsk3_25519_ChaChaPoly_BLAKE2s`
//! (`tests/data/cacophony_xxpsk3.json`, Unlicense) run through `snow` with
//! [`Resolver`]: a check of the resolver against an implementation other than
//! `snow`, with non-empty payloads and three transport messages each way.

use std::path::PathBuf;

use serde_json::Value;
use snow::{Builder, HandshakeState};

use super::describe::unhex;
use crate::noise::PROTOCOL_NAME;
use crate::resolver::Resolver;

#[test]
fn the_cacophony_xxpsk3_vector_passes_through_the_resolver() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/cacophony_xxpsk3.json");
    let file: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let v = &file["vectors"][0];
    assert_eq!(v["protocol_name"], PROTOCOL_NAME);
    let mut i = side(v, "init");
    let mut r = side(v, "resp");
    let messages = v["messages"].as_array().unwrap();
    let mut buf = vec![0u8; 65535];
    let mut out = vec![0u8; 65535];
    for (n, m) in messages.iter().take(3).enumerate() {
        let (tx, rx) = if n % 2 == 0 {
            (&mut i, &mut r)
        } else {
            (&mut r, &mut i)
        };
        let len = tx
            .write_message(&unhex(m["payload"].as_str().unwrap()), &mut buf)
            .unwrap();
        assert_eq!(
            buf[..len],
            unhex(m["ciphertext"].as_str().unwrap()),
            "message {n}"
        );
        let got = rx.read_message(&buf[..len], &mut out).unwrap();
        assert_eq!(
            out[..got],
            unhex(m["payload"].as_str().unwrap()),
            "message {n}"
        );
    }
    let hash = unhex(v["handshake_hash"].as_str().unwrap());
    assert_eq!(i.get_handshake_hash(), hash);
    assert_eq!(r.get_handshake_hash(), hash);
    let mut it = i.into_transport_mode().unwrap();
    let mut rt = r.into_transport_mode().unwrap();
    for (n, m) in messages.iter().enumerate().skip(3) {
        let (tx, rx) = if n % 2 == 0 {
            (&mut it, &mut rt)
        } else {
            (&mut rt, &mut it)
        };
        let len = tx
            .write_message(&unhex(m["payload"].as_str().unwrap()), &mut buf)
            .unwrap();
        assert_eq!(
            buf[..len],
            unhex(m["ciphertext"].as_str().unwrap()),
            "message {n}"
        );
        let got = rx.read_message(&buf[..len], &mut out).unwrap();
        assert_eq!(
            out[..got],
            unhex(m["payload"].as_str().unwrap()),
            "message {n}"
        );
    }
    assert_eq!(messages.len(), 6);
}

/// The initiator (`init`) or responder (`resp`) of the vector.
fn side(v: &Value, who: &str) -> HandshakeState {
    let get = |k: &str| unhex(v[format!("{who}_{k}")].as_str().unwrap());
    let psk: [u8; 32] = unhex(v[format!("{who}_psks")][0].as_str().unwrap())
        .try_into()
        .unwrap();
    let (prologue, s, e) = (get("prologue"), get("static"), get("ephemeral"));
    #[allow(clippy::disallowed_methods)]
    let b = Builder::with_resolver(PROTOCOL_NAME.parse().unwrap(), Box::new(Resolver))
        .fixed_ephemeral_key_for_testing_only(&e)
        .local_private_key(&s)
        .unwrap()
        .psk(3, &psk)
        .unwrap()
        .prologue(&prologue)
        .unwrap();
    if who == "init" {
        b.build_initiator().unwrap()
    } else {
        b.build_responder().unwrap()
    }
}
