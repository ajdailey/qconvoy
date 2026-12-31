//! Answering an `OFFER` from the records of its id.

use super::{Action, Active, Elsewhere, OfferRecords, ReceiverMachine, St, Transfer};
use crate::deadline::{Deadline, DeadlineKind};
use crate::frame::{Frame, Landed, Offer};
use crate::limits::{CHUNK_SIZE, chunk_count};
use crate::offer;
use crate::reason::Reason;

/// The answer to an offer.
enum Decision {
    Nak(Reason),
    /// `ACK` landed earlier with the recorded hash and name.
    Earlier {
        hash: [u8; 32],
        name: String,
    },
    Begin {
        landed_name: String,
        first_chunk: u64,
        /// Bytes from `first_chunk` to the end of the file.
        remaining: u64,
        /// The resume record does not fit the offer and is discarded.
        discard: bool,
    },
}

impl ReceiverMachine {
    /// The bytes still to be written by the transfer [`Self::resolve_offer`]
    /// with `records` would begin, `None` when it would begin none. Changes
    /// nothing. A caller whose sessions share ids claims the id when this is
    /// `Some`, reads the records again under the claim, and reserves the
    /// bytes before it resolves the offer.
    pub fn offer_remaining(&self, records: &OfferRecords) -> Option<u64> {
        let St::Offered(offer) = &self.st else {
            return None;
        };
        match self.decide(offer, records) {
            Decision::Begin { remaining, .. } => Some(remaining),
            _ => None,
        }
    }

    /// Answers the pending `OFFER` from the records of its id.
    ///
    /// Returns nothing unless the machine is waiting for records.
    pub fn resolve_offer(&mut self, records: &OfferRecords) -> Vec<Action> {
        if !matches!(self.st, St::Offered(_)) {
            return Vec::new();
        }
        let St::Offered(offer) = std::mem::replace(&mut self.st, St::Idle) else {
            return Vec::new();
        };
        self.deadline = Some(Deadline::new(DeadlineKind::Idle, 0));
        let id = offer.id;
        let (landed_name, first_chunk, discard) = match self.decide(&offer, records) {
            Decision::Nak(reason) => {
                return vec![Action::Send(Frame::Nak {
                    id,
                    reason: reason.into(),
                    text: Vec::new(),
                })];
            }
            Decision::Earlier { hash, name } => {
                return vec![Action::Send(Frame::Ack {
                    id,
                    landed: Landed::Earlier,
                    hash,
                    name: name.into_bytes(),
                })];
            }
            Decision::Begin {
                landed_name,
                first_chunk,
                discard,
                remaining: _,
            } => (landed_name, first_chunk, discard),
        };
        let mut actions = Vec::new();
        if records.elsewhere == Elsewhere::Transferring {
            actions.push(Action::Displace(id));
        }
        if discard {
            actions.push(Action::Discard(id));
        }
        let count = chunk_count(offer.size);
        let transfer = Transfer {
            id,
            size: offer.size,
            offered_name: offer.name,
            landed_name,
            first_chunk,
        };
        actions.push(Action::Begin(transfer.clone()));
        actions.push(Action::Send(Frame::Accept { id, first_chunk }));
        self.enter_transfer(Active {
            transfer,
            next: first_chunk,
            count,
        });
        actions
    }

    fn decide(&self, offer: &Offer, records: &OfferRecords) -> Decision {
        let landed_name = match offer::check(offer, records.now_unix_ms, self.config.max_file_size)
        {
            Ok(name) => name,
            Err(reason) => return Decision::Nak(reason),
        };
        if let Some(landed) = &records.landed {
            if landed.size != offer.size {
                return Decision::Nak(Reason::IdConflict);
            }
            return Decision::Earlier {
                hash: landed.hash,
                name: landed.landed_name.clone(),
            };
        }
        if records.elsewhere == Elsewhere::Landing {
            return Decision::Nak(Reason::InProgress);
        }
        let count = chunk_count(offer.size);
        let resume = records
            .staged
            .filter(|s| s.size == offer.size && s.confirmed_chunks <= count);
        let first_chunk = resume.map_or(0, |s| s.confirmed_chunks);
        let remaining = offer
            .size
            .saturating_sub(first_chunk.saturating_mul(CHUNK_SIZE));
        if records.landed_full {
            return Decision::Nak(Reason::LandedRecordsFull);
        }
        if remaining > records.free_bytes {
            return Decision::Nak(Reason::InsufficientSpace);
        }
        Decision::Begin {
            landed_name,
            first_chunk,
            remaining,
            discard: records.staged.is_some() && resume.is_none(),
        }
    }
}
