//! Layouts written out by hand from the specification tables.

use super::*;

const ID: MessageId = MessageId([
    0x01, 0x9a, 0xc8, 0x00, 0x00, 0x00, 0x70, 0x00, 0x80, 0, 0, 0, 0, 0, 0, 0x2a,
]);

fn round_trip(frame: &Frame, expected: &[u8]) {
    let bytes = frame.encode().unwrap();
    assert_eq!(bytes, expected, "{frame:?}");
    assert_eq!(&Frame::decode(&bytes).unwrap(), frame);
}

fn with_id(head: &[u8], tail: &[u8]) -> Vec<u8> {
    [head, &ID.0, tail].concat()
}

#[test]
fn every_frame_type_matches_its_layout() {
    round_trip(
        &Frame::Welcome {
            max_file_size: 0x0102,
            resume_retention_secs: 86_400,
        },
        &[0x10, 0, 0, 0, 0, 0, 0, 1, 2, 0, 1, 0x51, 0x80],
    );
    let offer = Frame::Offer(Offer {
        id: ID,
        size: 5,
        name: b"a.txt".to_vec(),
        extras: vec![ExtraField {
            key: b"k".to_vec(),
            value: b"vv".to_vec(),
        }],
    });
    let expected = with_id(
        &[0x11],
        &[
            0, 0, 0, 0, 0, 0, 0, 5, 0, 5, b'a', b'.', b't', b'x', b't', 1, 1, b'k', 0, 2, b'v',
            b'v',
        ],
    );
    round_trip(&offer, &expected);
    round_trip(
        &Frame::Accept {
            id: ID,
            first_chunk: 3,
        },
        &with_id(&[0x12], &[0, 0, 0, 0, 0, 0, 0, 3]),
    );
    round_trip(&Frame::Data(vec![9, 8, 7]), &[0x13, 9, 8, 7]);
    round_trip(
        &Frame::Abort {
            id: ID,
            disposition: Disposition::Retain,
        },
        &with_id(&[0x14], &[1]),
    );
    round_trip(
        &Frame::Ack {
            id: ID,
            landed: Landed::Earlier,
            hash: [7; 32],
            name: b"x".to_vec(),
        },
        &with_id(&[0x15], &[&[1][..], &[7; 32], &[0, 1, b'x']].concat()),
    );
    round_trip(
        &Frame::Nak {
            id: ID,
            reason: Reason::TooLarge.into(),
            text: b"no".to_vec(),
        },
        &with_id(&[0x16], &[0x22, 0, 2, b'n', b'o']),
    );
    round_trip(&Frame::Close, &[0x17]);
    round_trip(
        &Frame::Error {
            reason: Reason::Timeout.into(),
            text: Vec::new(),
        },
        &[0x18, 0x12, 0, 0],
    );
    let mut digest = vec![0x19];
    digest.extend_from_slice(&[0xab; 32]);
    round_trip(&Frame::Digest([0xab; 32]), &digest);
}

fn malformed(bytes: &[u8]) {
    assert_eq!(
        Frame::decode(bytes).map_err(DecodeError::reason),
        Err(Reason::MalformedFrame),
        "{bytes:02x?}"
    );
}

#[test]
fn layout_violations_are_malformed() {
    malformed(&[]);
    malformed(&[0x10, 0, 0]);
    malformed(&[0x17, 0]);
    malformed(&[0x13]);
    malformed(&[&[0x13][..], &[0u8; 32_769]].concat());
    malformed(&[0x19; 32]);
    malformed(&[0x19; 34]);
    malformed(&with_id(&[0x14], &[2]));
    malformed(&with_id(&[0x15], &[2, 0, 0]));
    malformed(&with_id(&[0x15], &[0, 0, 5, b'x']));
    malformed(&[&[0x18, 0x11, 0x02, 0x01][..], &[b'x'; 513]].concat());
    malformed(&[0x18; 65_520]);
}

#[test]
fn offer_limits_are_malformed() {
    let tail = |name_len: u16, name: &[u8], count: u8| {
        let mut t = vec![0u8; 8];
        t.extend_from_slice(&name_len.to_be_bytes());
        t.extend_from_slice(name);
        t.push(count);
        t
    };
    malformed(&with_id(&[0x11], &tail(0, b"", 0)));
    malformed(&with_id(&[0x11], &tail(256, &[b'a'; 256], 0)));
    malformed(&with_id(&[0x11], &tail(1, b"a", 33)));
    malformed(&with_id(&[0x11], &tail(1, b"a", 1)));
    let mut ok = tail(255, &[b'a'; 255], 32);
    for _ in 0..32 {
        ok.extend_from_slice(&[1, b'k', 0, 0]);
    }
    assert!(Frame::decode(&with_id(&[0x11], &ok)).is_ok());
}

#[test]
fn an_unknown_type_is_unexpected() {
    assert_eq!(Frame::decode(&[0x1a]), Err(DecodeError::UnknownType(0x1a)));
    assert_eq!(
        DecodeError::UnknownType(0).reason(),
        Reason::UnexpectedFrame
    );
}

#[test]
fn encode_refuses_frames_past_the_limits() {
    let offer = |name: Vec<u8>, extras: usize| {
        Frame::Offer(Offer {
            id: ID,
            size: 0,
            name,
            extras: vec![
                ExtraField {
                    key: b"k".to_vec(),
                    value: Vec::new()
                };
                extras
            ],
        })
    };
    assert!(offer(Vec::new(), 0).encode().is_err());
    assert!(offer(vec![b'a'; 256], 0).encode().is_err());
    assert!(offer(b"a".to_vec(), 33).encode().is_err());
    assert!(Frame::Data(Vec::new()).encode().is_err());
    let text = vec![b'x'; 513];
    let error = Frame::Error {
        reason: Reason::Timeout.into(),
        text,
    };
    assert!(error.encode().is_err());
    let ack = Frame::Ack {
        id: ID,
        landed: Landed::ThisSession,
        hash: [0; 32],
        name: vec![b'a'; 65_500],
    };
    assert!(ack.encode().is_err());
}
