//! Transport frame layouts: encode and decode of every frame type.
//!
//! Decoding checks layout and the limits whose violation is `MALFORMED_FRAME`.
//! The `OFFER` metadata rules, whose violation is `NAK`, are in
//! [`crate::offer`]. The receiver state machine checks the expected `DATA` length.

use std::fmt;

use crate::id::MessageId;
use crate::limits::{CHUNK_SIZE, MAX_EXTRA_FIELDS, MAX_NAME, MAX_PLAINTEXT, MAX_TEXT};
use crate::reason::{Reason, ReasonCode};

#[cfg(test)]
mod tests;

/// The first plaintext byte of a transport frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameType {
    /// `0x10`, receiver to sender.
    Welcome,
    /// `0x11`, sender to receiver.
    Offer,
    /// `0x12`, receiver to sender.
    Accept,
    /// `0x13`, sender to receiver.
    Data,
    /// `0x14`, sender to receiver.
    Abort,
    /// `0x15`, receiver to sender.
    Ack,
    /// `0x16`, receiver to sender.
    Nak,
    /// `0x17`, either direction.
    Close,
    /// `0x18`, either direction.
    Error,
    /// `0x19`, sender to receiver.
    Digest,
}

impl FrameType {
    /// The type byte.
    pub fn byte(self) -> u8 {
        match self {
            FrameType::Welcome => 0x10,
            FrameType::Offer => 0x11,
            FrameType::Accept => 0x12,
            FrameType::Data => 0x13,
            FrameType::Abort => 0x14,
            FrameType::Ack => 0x15,
            FrameType::Nak => 0x16,
            FrameType::Close => 0x17,
            FrameType::Error => 0x18,
            FrameType::Digest => 0x19,
        }
    }

    /// The type for a byte, or `None` for an unknown type.
    pub fn from_byte(byte: u8) -> Option<FrameType> {
        Some(match byte {
            0x10 => FrameType::Welcome,
            0x11 => FrameType::Offer,
            0x12 => FrameType::Accept,
            0x13 => FrameType::Data,
            0x14 => FrameType::Abort,
            0x15 => FrameType::Ack,
            0x16 => FrameType::Nak,
            0x17 => FrameType::Close,
            0x18 => FrameType::Error,
            0x19 => FrameType::Digest,
            _ => return None,
        })
    }

    /// The type of a plaintext, from its first byte.
    pub fn of(plaintext: &[u8]) -> Result<FrameType, DecodeError> {
        let byte = *plaintext
            .first()
            .ok_or(DecodeError::Malformed("empty plaintext"))?;
        FrameType::from_byte(byte).ok_or(DecodeError::UnknownType(byte))
    }
}

/// What the receiver does with the staged data on `ABORT`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Disposition {
    /// 0: discard it.
    Discard,
    /// 1: retain it for resume.
    Retain,
}

/// Whether `ACK` reports a landing by this session or an earlier one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Landed {
    /// 0: landed by this session.
    ThisSession,
    /// 1: landed earlier; nothing was landed again.
    Earlier,
}

/// One `OFFER` extra field, as received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtraField {
    /// Key bytes.
    pub key: Vec<u8>,
    /// Value bytes.
    pub value: Vec<u8>,
}

/// The fields of `OFFER`. Name and extra fields are raw bytes; the receiver
/// validates them with [`crate::offer::check`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// Message id.
    pub id: MessageId,
    /// File size in bytes.
    pub size: u64,
    /// Offered name, 1 to 255 bytes.
    pub name: Vec<u8>,
    /// Extra fields, at most 32.
    pub extras: Vec<ExtraField>,
}

/// A decoded transport frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frame {
    /// Session start.
    Welcome {
        /// Maximum file size in bytes, 0 for no limit.
        max_file_size: u64,
        /// Resume retention in seconds.
        resume_retention_secs: u32,
    },
    /// A file offer.
    Offer(Offer),
    /// Acceptance of an offer.
    Accept {
        /// Message id, as offered.
        id: MessageId,
        /// First chunk the sender sends.
        first_chunk: u64,
    },
    /// One chunk, 1 to 32768 bytes.
    Data(Vec<u8>),
    /// The sender ends the message in flight.
    Abort {
        /// Message id.
        id: MessageId,
        /// What happens to the staged data.
        disposition: Disposition,
    },
    /// The file is landed.
    Ack {
        /// Message id.
        id: MessageId,
        /// Which session landed it.
        landed: Landed,
        /// BLAKE3 hash of the landed file, as verified at landing.
        hash: [u8; 32],
        /// Name in the landing directory.
        name: Vec<u8>,
    },
    /// The message is refused.
    Nak {
        /// Message id.
        id: MessageId,
        /// Refusal reason.
        reason: ReasonCode,
        /// Operator text, at most 512 bytes.
        text: Vec<u8>,
    },
    /// The session ends with no message in flight.
    Close,
    /// The session ends.
    Error {
        /// Refusal reason.
        reason: ReasonCode,
        /// Operator text, at most 512 bytes.
        text: Vec<u8>,
    },
    /// The whole-file BLAKE3 hash after the last chunk.
    Digest([u8; 32]),
}

/// A plaintext that is not a valid frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    /// The type byte is not defined: `UNEXPECTED_FRAME`.
    UnknownType(u8),
    /// The layout or a `MALFORMED_FRAME` limit is broken; names the field.
    Malformed(&'static str),
}

impl DecodeError {
    /// The reason the receiving peer sends in `ERROR`.
    pub fn reason(self) -> Reason {
        match self {
            DecodeError::UnknownType(_) => Reason::UnexpectedFrame,
            DecodeError::Malformed(_) => Reason::MalformedFrame,
        }
    }
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DecodeError::UnknownType(t) => write!(f, "unknown frame type 0x{t:02x}"),
            DecodeError::Malformed(what) => write!(f, "malformed frame: {what}"),
        }
    }
}

impl std::error::Error for DecodeError {}

/// A frame whose fields break a layout limit, so it cannot be encoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EncodeError(pub &'static str);

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cannot encode frame: {}", self.0)
    }
}

impl std::error::Error for EncodeError {}

impl Frame {
    /// The frame's type.
    pub fn frame_type(&self) -> FrameType {
        match self {
            Frame::Welcome { .. } => FrameType::Welcome,
            Frame::Offer(_) => FrameType::Offer,
            Frame::Accept { .. } => FrameType::Accept,
            Frame::Data(_) => FrameType::Data,
            Frame::Abort { .. } => FrameType::Abort,
            Frame::Ack { .. } => FrameType::Ack,
            Frame::Nak { .. } => FrameType::Nak,
            Frame::Close => FrameType::Close,
            Frame::Error { .. } => FrameType::Error,
            Frame::Digest(_) => FrameType::Digest,
        }
    }

    /// The plaintext of the frame, at most 65519 bytes.
    pub fn encode(&self) -> Result<Vec<u8>, EncodeError> {
        let mut out = vec![self.frame_type().byte()];
        match self {
            Frame::Welcome {
                max_file_size,
                resume_retention_secs,
            } => {
                out.extend_from_slice(&max_file_size.to_be_bytes());
                out.extend_from_slice(&resume_retention_secs.to_be_bytes());
            }
            Frame::Offer(offer) => {
                if offer.name.is_empty() || offer.name.len() > MAX_NAME {
                    return Err(EncodeError("name length outside 1 to 255"));
                }
                if offer.extras.len() > MAX_EXTRA_FIELDS {
                    return Err(EncodeError("more than 32 extra fields"));
                }
                out.extend_from_slice(&offer.id.0);
                out.extend_from_slice(&offer.size.to_be_bytes());
                put_u16_bytes(&mut out, &offer.name, "name")?;
                out.push(
                    u8::try_from(offer.extras.len())
                        .map_err(|_| EncodeError("more than 32 extra fields"))?,
                );
                for field in &offer.extras {
                    let key_len = u8::try_from(field.key.len())
                        .map_err(|_| EncodeError("extra key length"))?;
                    out.push(key_len);
                    out.extend_from_slice(&field.key);
                    put_u16_bytes(&mut out, &field.value, "extra value")?;
                }
            }
            Frame::Accept { id, first_chunk } => {
                out.extend_from_slice(&id.0);
                out.extend_from_slice(&first_chunk.to_be_bytes());
            }
            Frame::Data(chunk) => {
                if chunk.is_empty() || chunk.len() as u64 > CHUNK_SIZE {
                    return Err(EncodeError("chunk length outside 1 to 32768"));
                }
                out.extend_from_slice(chunk);
            }
            Frame::Abort { id, disposition } => {
                out.extend_from_slice(&id.0);
                out.push(match disposition {
                    Disposition::Discard => 0,
                    Disposition::Retain => 1,
                });
            }
            Frame::Ack {
                id,
                landed,
                hash,
                name,
            } => {
                out.extend_from_slice(&id.0);
                out.push(match landed {
                    Landed::ThisSession => 0,
                    Landed::Earlier => 1,
                });
                out.extend_from_slice(hash);
                put_u16_bytes(&mut out, name, "landed name")?;
            }
            Frame::Nak { id, reason, text } => {
                out.extend_from_slice(&id.0);
                out.push(reason.0);
                put_text(&mut out, text)?;
            }
            Frame::Close => {}
            Frame::Error { reason, text } => {
                out.push(reason.0);
                put_text(&mut out, text)?;
            }
            Frame::Digest(hash) => out.extend_from_slice(hash),
        }
        if out.len() > MAX_PLAINTEXT {
            return Err(EncodeError("plaintext over 65519 bytes"));
        }
        Ok(out)
    }

    /// Decodes a transport plaintext.
    pub fn decode(plaintext: &[u8]) -> Result<Frame, DecodeError> {
        let frame_type = FrameType::of(plaintext)?;
        if plaintext.len() > MAX_PLAINTEXT {
            return Err(DecodeError::Malformed("plaintext over 65519 bytes"));
        }
        let mut r = Reader(plaintext.get(1..).unwrap_or_default());
        let frame = match frame_type {
            FrameType::Welcome => Frame::Welcome {
                max_file_size: r.u64()?,
                resume_retention_secs: r.u32()?,
            },
            FrameType::Offer => {
                let id = r.id()?;
                let size = r.u64()?;
                let name_len = usize::from(r.u16()?);
                if name_len == 0 || name_len > MAX_NAME {
                    return Err(DecodeError::Malformed("name length outside 1 to 255"));
                }
                let name = r.take(name_len)?.to_vec();
                let count = usize::from(r.u8()?);
                if count > MAX_EXTRA_FIELDS {
                    return Err(DecodeError::Malformed("more than 32 extra fields"));
                }
                let extras = (0..count)
                    .map(|_| {
                        let key_len = usize::from(r.u8()?);
                        let key = r.take(key_len)?.to_vec();
                        let value_len = usize::from(r.u16()?);
                        let value = r.take(value_len)?.to_vec();
                        Ok(ExtraField { key, value })
                    })
                    .collect::<Result<Vec<_>, DecodeError>>()?;
                Frame::Offer(Offer {
                    id,
                    size,
                    name,
                    extras,
                })
            }
            FrameType::Accept => Frame::Accept {
                id: r.id()?,
                first_chunk: r.u64()?,
            },
            FrameType::Data => {
                let chunk = r.rest();
                if chunk.is_empty() || chunk.len() as u64 > CHUNK_SIZE {
                    return Err(DecodeError::Malformed("chunk length outside 1 to 32768"));
                }
                Frame::Data(chunk.to_vec())
            }
            FrameType::Abort => Frame::Abort {
                id: r.id()?,
                disposition: match r.u8()? {
                    0 => Disposition::Discard,
                    1 => Disposition::Retain,
                    _ => return Err(DecodeError::Malformed("abort disposition")),
                },
            },
            FrameType::Ack => {
                let id = r.id()?;
                let landed = match r.u8()? {
                    0 => Landed::ThisSession,
                    1 => Landed::Earlier,
                    _ => return Err(DecodeError::Malformed("ack landed flag")),
                };
                let mut hash = [0u8; 32];
                hash.copy_from_slice(r.take(32)?);
                let len = usize::from(r.u16()?);
                Frame::Ack {
                    id,
                    landed,
                    hash,
                    name: r.take(len)?.to_vec(),
                }
            }
            FrameType::Nak => Frame::Nak {
                id: r.id()?,
                reason: ReasonCode(r.u8()?),
                text: r.text()?,
            },
            FrameType::Close => Frame::Close,
            FrameType::Error => Frame::Error {
                reason: ReasonCode(r.u8()?),
                text: r.text()?,
            },
            FrameType::Digest => {
                let mut hash = [0u8; 32];
                hash.copy_from_slice(r.take(32)?);
                Frame::Digest(hash)
            }
        };
        r.finish()?;
        Ok(frame)
    }
}

fn put_u16_bytes(out: &mut Vec<u8>, bytes: &[u8], what: &'static str) -> Result<(), EncodeError> {
    let len = u16::try_from(bytes.len()).map_err(|_| EncodeError(what))?;
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(bytes);
    Ok(())
}

fn put_text(out: &mut Vec<u8>, text: &[u8]) -> Result<(), EncodeError> {
    if text.len() > MAX_TEXT {
        return Err(EncodeError("text over 512 bytes"));
    }
    put_u16_bytes(out, text, "text")
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        if self.0.len() < n {
            return Err(DecodeError::Malformed("frame shorter than its layout"));
        }
        let (head, tail) = self.0.split_at(n);
        self.0 = tail;
        Ok(head)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], DecodeError> {
        let mut a = [0u8; N];
        a.copy_from_slice(self.take(N)?);
        Ok(a)
    }

    fn u8(&mut self) -> Result<u8, DecodeError> {
        Ok(self.array::<1>()?[0])
    }

    fn u16(&mut self) -> Result<u16, DecodeError> {
        self.array().map(u16::from_be_bytes)
    }

    fn u32(&mut self) -> Result<u32, DecodeError> {
        self.array().map(u32::from_be_bytes)
    }

    fn u64(&mut self) -> Result<u64, DecodeError> {
        self.array().map(u64::from_be_bytes)
    }

    fn id(&mut self) -> Result<MessageId, DecodeError> {
        self.array().map(MessageId)
    }

    fn text(&mut self) -> Result<Vec<u8>, DecodeError> {
        let len = usize::from(self.u16()?);
        if len > MAX_TEXT {
            return Err(DecodeError::Malformed("text over 512 bytes"));
        }
        Ok(self.take(len)?.to_vec())
    }

    fn rest(&mut self) -> &'a [u8] {
        std::mem::take(&mut self.0)
    }

    fn finish(self) -> Result<(), DecodeError> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(DecodeError::Malformed("bytes after the last field"))
        }
    }
}
