//! JSON descriptions of frames and receiver actions for the vector file.

use serde_json::{Value, json};

use crate::frame::{Disposition, Frame, Landed};
use crate::reason::ReasonCode;
use crate::receiver::{Action, ReceiverState};

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

fn reason(code: ReasonCode) -> Value {
    match code.known() {
        Some(r) => json!(r.name()),
        None => json!(code.0),
    }
}

fn text(bytes: &[u8]) -> Value {
    json!(String::from_utf8_lossy(bytes))
}

/// The fields of a frame. `DATA` gives its length; its bytes are in the vector that uses it.
pub fn fields(frame: &Frame) -> Value {
    match frame {
        Frame::Welcome {
            max_file_size,
            resume_retention_secs,
        } => json!({
            "type": "WELCOME",
            "max_file_size": max_file_size,
            "resume_retention_secs": resume_retention_secs,
        }),
        Frame::Offer(o) => json!({
            "type": "OFFER",
            "id": o.id.to_string(),
            "size": o.size,
            "name": text(&o.name),
            "extras": o.extras.iter().map(|f| json!({"key": text(&f.key), "value": text(&f.value)})).collect::<Vec<_>>(),
        }),
        Frame::Accept { id, first_chunk } => {
            json!({"type": "ACCEPT", "id": id.to_string(), "first_chunk": first_chunk})
        }
        Frame::Data(chunk) => json!({"type": "DATA", "length": chunk.len()}),
        Frame::Abort { id, disposition } => json!({
            "type": "ABORT",
            "id": id.to_string(),
            "disposition": match disposition {
                Disposition::Discard => "discard",
                Disposition::Retain => "retain",
            },
        }),
        Frame::Ack {
            id,
            landed,
            hash,
            name,
        } => json!({
            "type": "ACK",
            "id": id.to_string(),
            "landed": match landed {
                Landed::ThisSession => "this_session",
                Landed::Earlier => "earlier",
            },
            "hash": hex(hash),
            "name": text(name),
        }),
        Frame::Nak {
            id,
            reason: code,
            text: t,
        } => json!({"type": "NAK", "id": id.to_string(), "reason": reason(*code), "text": text(t)}),
        Frame::Close => json!({"type": "CLOSE"}),
        Frame::Error {
            reason: code,
            text: t,
        } => {
            json!({"type": "ERROR", "reason": reason(*code), "text": text(t)})
        }
        Frame::Digest(hash) => json!({"type": "DIGEST", "hash": hex(hash)}),
    }
}

/// A frame with its fields and, except for `DATA`, its plaintext.
pub fn frame(frame: &Frame) -> Value {
    let mut v = fields(frame);
    if !matches!(frame, Frame::Data(_)) {
        v["plaintext"] = json!(hex(&frame.encode().unwrap()));
    }
    v
}

pub fn action(action: &Action) -> Value {
    match action {
        Action::Send(f) => json!({"send": frame(f)}),
        Action::LookUp { id, size } => json!({"look_up": {"id": id.to_string(), "size": size}}),
        Action::Discard(id) => json!({"discard": id.to_string()}),
        Action::Displace(id) => json!({"displace": id.to_string()}),
        Action::Begin(t) => json!({"begin": {
            "id": t.id.to_string(),
            "size": t.size,
            "landed_name": t.landed_name,
            "first_chunk": t.first_chunk,
        }}),
        Action::Stage { index, data, .. } => {
            json!({"stage": {"index": index, "length": data.len()}})
        }
        Action::Land { id, hash } => json!({"land": {"id": id.to_string(), "hash": hex(hash)}}),
        Action::Release(id) => json!({"release": id.to_string()}),
        Action::Close => json!("close"),
    }
}

pub fn state(state: ReceiverState) -> &'static str {
    match state {
        ReceiverState::Preamble => "PREAMBLE",
        ReceiverState::Handshake => "HANDSHAKE",
        ReceiverState::Idle => "IDLE",
        ReceiverState::Receiving => "RECEIVING",
        ReceiverState::AwaitingDigest => "AWAITING_DIGEST",
        ReceiverState::Landing => "LANDING",
        ReceiverState::Closed => "closed",
    }
}
