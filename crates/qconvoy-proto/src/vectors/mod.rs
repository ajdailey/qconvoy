//! Generator and checks for `vectors/v1.json`.
//!
//! Regenerate with `cargo test -p qconvoy-proto -- --ignored regenerate_vectors`.
//! A vector that moves is a protocol change.

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::frame::{Disposition, ExtraField, Frame, Landed, Offer};
use crate::id::MessageId;
use crate::key::Psk;
use crate::names::{candidate, landed_name};
use crate::noise::{Handshake, MESSAGE_LENS, PROTOCOL_NAME, Role, Transport};
use crate::preamble::{SUPPORTED, VersionRange, prologue, receiver_preamble, sender_preamble};
use crate::reason::Reason;

mod admission;
mod cacophony;
mod describe;
mod transcripts;

use describe::{fields, hex, unhex};

/// Receiver clock and id timestamp in the vectors: 2026-11-28T00:00:00Z.
pub const NOW: u64 = 1_795_824_000_000;
/// The generated file: one full chunk and a short last chunk.
pub const FILE_SIZE: u64 = 32_768 + 1000;

pub fn id(n: u8) -> MessageId {
    MessageId::new_v7(NOW, [n, 0, 0, 0, 0, 0, 0, 0, 0, n])
}

/// Byte `i` is `i mod 251`; `changed` sets byte 0 to `ff`.
pub fn file(size: u64, changed: bool) -> Vec<u8> {
    let mut content: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
    if changed {
        content[0] = 0xff;
    }
    content
}

fn seq(start: u8) -> [u8; 32] {
    std::array::from_fn(|i| start.wrapping_add(i as u8))
}

struct Inputs {
    psk: Psk,
    wrong_psk: Psk,
    sender_static: [u8; 32],
    sender_ephemeral: [u8; 32],
    receiver_static: [u8; 32],
    receiver_ephemeral: [u8; 32],
    prologue: [u8; 16],
}

fn inputs() -> Inputs {
    let s = sender_preamble(SUPPORTED);
    let (l, _) = receiver_preamble(SUPPORTED, SUPPORTED);
    Inputs {
        psk: Psk::from_bytes(seq(0x00)),
        wrong_psk: Psk::from_bytes(seq(0xa0)),
        sender_static: seq(0x20),
        sender_ephemeral: seq(0x40),
        receiver_static: seq(0x60),
        receiver_ephemeral: seq(0x80),
        prologue: prologue(&s, &l),
    }
}

fn handshakes(i: &Inputs, sender_psk: &Psk) -> (Handshake, Handshake) {
    let s = Handshake::with_fixed_keys(
        Role::Sender,
        sender_psk,
        &i.prologue,
        &i.sender_static,
        &i.sender_ephemeral,
    );
    let l = Handshake::with_fixed_keys(
        Role::Receiver,
        &i.psk,
        &i.prologue,
        &i.receiver_static,
        &i.receiver_ephemeral,
    );
    (s.unwrap(), l.unwrap())
}

/// Runs the fixed handshake; returns the three framed messages, the hash and both transports.
fn run_handshake(i: &Inputs) -> ([Vec<u8>; 3], Vec<u8>, Transport, Transport) {
    let (mut s, mut l) = handshakes(i, &i.psk);
    let m1 = s.write_message().unwrap();
    l.read_message(&m1[2..]).unwrap();
    let m2 = l.write_message().unwrap();
    s.read_message(&m2[2..]).unwrap();
    let m3 = s.write_message().unwrap();
    l.read_message(&m3[2..]).unwrap();
    let hash = s.handshake_hash();
    assert_eq!(hash, l.handshake_hash());
    let (st, lt) = (s.into_transport().unwrap(), l.into_transport().unwrap());
    ([m1, m2, m3], hash, st, lt)
}

fn keys(i: &Inputs) -> Value {
    let text = i.psk.to_key_text().as_str().to_owned();
    let digits = &text["qconvoy-key-v1:".len()..];
    let parses = [
        text.clone(),
        format!("qconvoy-key-v1:{}", digits.to_uppercase()),
        format!("  {text}\r\n"),
        format!("\t{text}\n"),
    ];
    let rejected = [
        String::new(),
        text.replace("qconvoy-key-v1:", "QCONVOY-KEY-V1:"),
        text[..text.len() - 1].to_string(),
        format!("{text}0"),
        text.replace("0a", "0g"),
        format!("qconvoy-key-v2:{digits}"),
        format!("{text} x"),
    ];
    json!({
        "psk": hex(i.psk.as_bytes()),
        "key_text": text,
        "written_key_text": i.psk.to_key_line().as_str(),
        "fingerprint": i.psk.fingerprint().to_string(),
        "parses": parses.iter().map(|t| json!({"text": t, "psk": hex(Psk::parse(t).unwrap().as_bytes())})).collect::<Vec<_>>(),
        "rejected": rejected.iter().inspect(|t| assert!(Psk::parse(t).is_err())).collect::<Vec<_>>(),
    })
}

fn preambles(i: &Inputs) -> Value {
    let s = sender_preamble(SUPPORTED);
    let (l, _) = receiver_preamble(SUPPORTED, SUPPORTED);
    let other = VersionRange {
        lowest: 2,
        highest: 3,
    };
    let (refused, selected) = receiver_preamble(other, SUPPORTED);
    assert_eq!(selected, None);
    json!({
        "sender": hex(&s),
        "receiver": hex(&l),
        "prologue": hex(&i.prologue),
        "version_unsupported": {"sender": hex(&sender_preamble(other)), "receiver": hex(&refused)},
    })
}

fn transport_frames(st: &mut Transport, lt: &mut Transport, content: &[u8]) -> Value {
    let offer = |n: u8, size: u64, name: &str| {
        Frame::Offer(Offer {
            id: id(n),
            size,
            name: name.as_bytes().to_vec(),
            extras: vec![ExtraField {
                key: b"source.host".to_vec(),
                value: b"mock-host".to_vec(),
            }],
        })
    };
    let error = |reason: Reason, text: &[u8]| Frame::Error {
        reason: reason.into(),
        text: text.to_vec(),
    };
    let to_sender = [
        true, false, true, false, false, false, true, false, true, false, true, false, true, false,
        false, true,
    ];
    let frames = [
        Frame::Welcome {
            max_file_size: 0,
            resume_retention_secs: 86_400,
        },
        offer(1, FILE_SIZE, "report.bin"),
        Frame::Accept {
            id: id(1),
            first_chunk: 0,
        },
        Frame::Data(content[..32_768].to_vec()),
        Frame::Data(content[32_768..].to_vec()),
        Frame::Digest(*blake3::hash(content).as_bytes()),
        Frame::Ack {
            id: id(1),
            landed: Landed::ThisSession,
            hash: *blake3::hash(content).as_bytes(),
            name: b"report.bin".to_vec(),
        },
        offer(2, 10, "a:b.txt"),
        Frame::Nak {
            id: id(2),
            reason: Reason::TooLarge.into(),
            text: b"over the size limit".to_vec(),
        },
        offer(3, 10, "c.txt"),
        Frame::Accept {
            id: id(3),
            first_chunk: 0,
        },
        Frame::Abort {
            id: id(3),
            disposition: Disposition::Retain,
        },
        error(Reason::Timeout, b"idle"),
        error(Reason::UnexpectedFrame, b""),
        Frame::Close,
        Frame::Close,
    ];
    let out: Vec<Value> = frames
        .iter()
        .zip(to_sender)
        .map(|(frame, to_sender)| {
            let (tx, rx, direction) = if to_sender {
                (&mut *lt, &mut *st, "receiver_to_sender")
            } else {
                (&mut *st, &mut *lt, "sender_to_receiver")
            };
            let plaintext = frame.encode().unwrap();
            let nonce = tx.sending_nonce();
            let wire = tx.seal(&plaintext).unwrap();
            assert_eq!(rx.open(&wire[2..]).unwrap(), plaintext);
            json!({
                "direction": direction,
                "nonce": nonce,
                "fields": fields(frame),
                "plaintext": hex(&plaintext),
                "wire": hex(&wire),
            })
        })
        .collect();
    Value::Array(out)
}

fn negative_cases(i: &Inputs, welcome_wire: &[u8]) -> Value {
    let (mut s, mut l) = handshakes(i, &i.wrong_psk);
    let m1 = s.write_message().unwrap();
    l.read_message(&m1[2..]).unwrap();
    let m2 = l.write_message().unwrap();
    s.read_message(&m2[2..]).unwrap();
    let m3 = s.write_message().unwrap();
    assert_eq!(l.read_message(&m3[2..]), Err(Reason::AuthFailed));

    let mut tampered = welcome_wire.to_vec();
    let last = tampered.len() - 1;
    tampered[last] ^= 0x01;

    let (_, _, mut st, mut lt) = run_handshake(i);
    let offer = Frame::Offer(Offer {
        id: id(1),
        size: FILE_SIZE,
        name: b"report.bin".to_vec(),
        extras: Vec::new(),
    });
    let mut truncated = offer.encode().unwrap();
    truncated.pop();
    let truncated_wire = st.seal(&truncated).unwrap();
    let opened = lt.open(&truncated_wire[2..]).unwrap();
    assert_eq!(
        Frame::decode(&opened).map_err(|e| e.reason()),
        Err(Reason::MalformedFrame)
    );
    let malformed_reply = Frame::Error {
        reason: Reason::MalformedFrame.into(),
        text: Vec::new(),
    };

    let (mut s, mut l) = handshakes(i, &i.psk);
    let payload_m1 = s.write_with_payload(b"x").unwrap();
    assert_eq!(
        l.read_message(&payload_m1[2..]),
        Err(Reason::MalformedFrame)
    );

    json!([
        {"case": "message 3 under a wrong PSK", "sender_psk": hex(i.wrong_psk.as_bytes()),
         "message3": hex(&m3), "receiver_reply": hex(&crate::framing::refusal(Reason::AuthFailed)), "then": "close"},
        {"case": "tampered tag", "description": "WELCOME wire with the last tag byte xor 01",
         "wire": hex(&tampered), "expected": "decryption fails; the sender closes with no reply"},
        {"case": "truncated frame", "description": "OFFER plaintext missing its final byte, the first sender transport message",
         "nonce": 0, "plaintext": hex(&truncated), "wire": hex(&truncated_wire),
         "receiver_reply_plaintext": hex(&malformed_reply.encode().unwrap()), "then": "close"},
        {"case": "cleartext refusal", "wire": hex(&crate::framing::refusal(Reason::Timeout)),
         "expected": "the sender reports TIMEOUT and closes"},
        {"case": "wrong magic", "sender_preamble": hex(b"QCVZ\x01\x01\0\0"), "expected": "the receiver closes with no reply"},
        {"case": "inverted version range", "sender_preamble": hex(b"QCVY\x02\x01\0\0"), "expected": "the receiver closes with no reply"},
        {"case": "non-empty handshake payload", "description": "message 1 with the 1-byte payload 78",
         "message1": hex(&payload_m1), "receiver_reply": hex(&crate::framing::refusal(Reason::MalformedFrame)), "then": "close"},
    ])
}

fn names() -> Value {
    let long_device = format!("CON.{}", "x".repeat(251));
    let offered: [&[u8]; 28] = [
        b"report.txt",
        b"a:b.txt",
        b"<>|?*\"",
        b"tab\there\x7f",
        "zw\u{200b}sp\u{feff}.txt".as_bytes(),
        "caf\u{e9}.txt".as_bytes(),
        b"trailing. . ",
        b" leading space",
        b"CON",
        b"con.txt",
        b"COM1.tar.gz",
        b"lpt9",
        b"COM0",
        b"lpt0.log",
        "COM\u{b9}.txt".as_bytes(),
        "lpt\u{b3}".as_bytes(),
        b"CONIN$",
        b"conout$.txt",
        b"aux.",
        b"",
        b".",
        b"..",
        b"...",
        b"a/b",
        b"a\\b",
        b"a\0b",
        b"\xff.txt",
        long_device.as_bytes(),
    ];
    let mapped: Vec<Value> = offered
        .iter()
        .map(|o| match landed_name(o) {
            Ok(name) => json!({"offered": hex(o), "landed": name}),
            Err(r) => json!({"offered": hex(o), "refused": r.name()}),
        })
        .collect();
    let collisions: Vec<Value> = [
        ("report.txt", 1),
        ("a.tar.gz", 2),
        (".bashrc", 1),
        ("README", 10),
    ]
    .into_iter()
    .map(|(name, n)| (name.to_string(), n))
    .chain([
        (format!("{}.txt", "a".repeat(251)), 1),
        (format!("{}.txt", "a".repeat(251)), 10),
        (format!("{}.txt", "\u{e9}".repeat(125)), 1),
        (format!("a.{}", "x".repeat(253)), 1),
    ])
    .map(|(name, n)| json!({"landed": name, "n": n, "candidate": candidate(&name, n)}))
    .collect();
    json!({"mapping": mapped, "collisions": collisions})
}

fn generate() -> String {
    let i = inputs();
    let content = file(FILE_SIZE, false);
    let ([m1, m2, m3], hash, mut st, mut lt) = run_handshake(&i);
    assert_eq!([m1.len() - 2, m2.len() - 2, m3.len() - 2], MESSAGE_LENS);
    let frames = transport_frames(&mut st, &mut lt, &content);
    let welcome_wire = unhex(frames[0]["wire"].as_str().unwrap());
    let blake = |c: &[u8]| hex(blake3::hash(c).as_bytes());
    let v = json!({
        "protocol": "QConvoy v1",
        "noise": PROTOCOL_NAME,
        "keys": keys(&i),
        "fixed_handshake_inputs": {
            "sender_static_private": hex(&i.sender_static),
            "sender_ephemeral_private": hex(&i.sender_ephemeral),
            "receiver_static_private": hex(&i.receiver_static),
            "receiver_ephemeral_private": hex(&i.receiver_ephemeral),
        },
        "preambles": preambles(&i),
        "admission": admission::group(&i.psk, &i.wrong_psk),
        "handshake": {
            "message1": hex(&m1),
            "message2": hex(&m2),
            "message3": hex(&m3),
            "handshake_hash": hex(&hash),
        },
        "files": {
            "generated_file": {"size": FILE_SIZE, "content": "byte i is i mod 251", "blake3": blake(&content)},
            "changed_file": {"size": FILE_SIZE, "content": "generated_file with byte 0 set to ff", "blake3": blake(&file(FILE_SIZE, true))},
            "resized_file": {"size": FILE_SIZE + 1, "content": "byte i is i mod 251", "blake3": blake(&file(FILE_SIZE + 1, false))},
        },
        "transport_frames": frames,
        "negative_cases": negative_cases(&i, &welcome_wire),
        "names": names(),
        "transcripts": {
            "receiver_config": {
                "max_file_size": transcripts::CONFIG.max_file_size,
                "resume_retention_secs": transcripts::CONFIG.resume_retention_secs,
            },
            "cases": transcripts::transcripts(),
        },
    });
    let mut text = serde_json::to_string_pretty(&v).unwrap();
    text.push('\n');
    text
}

fn path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../vectors/v1.json")
}

#[test]
#[ignore = "writes vectors/v1.json"]
fn regenerate_vectors() {
    std::fs::write(path(), generate()).unwrap();
}

#[test]
fn the_committed_vectors_match_the_generator() {
    let committed = std::fs::read_to_string(path()).expect("read vectors/v1.json");
    let generated = generate();
    let first_diff = committed
        .lines()
        .zip(generated.lines())
        .position(|(a, b)| a != b);
    assert!(
        committed == generated,
        "vectors/v1.json differs from the generator at line {first_diff:?}; a moved vector is a protocol change"
    );
}

#[test]
fn the_committed_vectors_replay_from_their_inputs() {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(path()).unwrap()).unwrap();
    let get = |p: &str| unhex(v.pointer(p).and_then(Value::as_str).unwrap());
    let key = |p: &str| -> [u8; 32] { get(p).try_into().unwrap() };
    let psk = Psk::from_bytes(key("/keys/psk"));
    assert_eq!(
        Psk::parse(v["keys"]["key_text"].as_str().unwrap()),
        Ok(psk.clone())
    );
    admission::replay(&v["admission"], &psk);
    let prologue: [u8; 16] = get("/preambles/prologue").try_into().unwrap();
    let mut l = Handshake::with_fixed_keys(
        Role::Receiver,
        &psk,
        &prologue,
        &key("/fixed_handshake_inputs/receiver_static_private"),
        &key("/fixed_handshake_inputs/receiver_ephemeral_private"),
    )
    .unwrap();
    l.read_message(&get("/handshake/message1")[2..]).unwrap();
    assert_eq!(l.write_message().unwrap(), get("/handshake/message2"));
    l.read_message(&get("/handshake/message3")[2..]).unwrap();
    assert_eq!(l.handshake_hash(), get("/handshake/handshake_hash"));
    let mut lt = l.into_transport().unwrap();
    for f in v["transport_frames"].as_array().unwrap() {
        let wire = unhex(f["wire"].as_str().unwrap());
        let plaintext = unhex(f["plaintext"].as_str().unwrap());
        if f["direction"] == "sender_to_receiver" {
            assert_eq!(lt.receiving_nonce(), f["nonce"].as_u64().unwrap());
            assert_eq!(lt.open(&wire[2..]).unwrap(), plaintext);
        } else {
            assert_eq!(lt.sending_nonce(), f["nonce"].as_u64().unwrap());
            assert_eq!(lt.seal(&plaintext).unwrap(), wire);
        }
        assert_eq!(fields(&Frame::decode(&plaintext).unwrap()), f["fields"]);
    }
    for n in v["names"]["mapping"].as_array().unwrap() {
        let landed = landed_name(&unhex(n["offered"].as_str().unwrap()));
        match landed {
            Ok(name) => assert_eq!(n["landed"], name),
            Err(r) => assert_eq!(n["refused"], r.name()),
        }
    }
    for c in v["names"]["collisions"].as_array().unwrap() {
        let name = c["landed"].as_str().unwrap();
        assert_eq!(c["candidate"], candidate(name, c["n"].as_u64().unwrap()));
    }
}
