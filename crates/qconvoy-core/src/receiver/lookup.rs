//! The records an `OFFER` is resolved against.
//!
//! The landing thread writes the landed record, then removes the id's slot
//! from the registry, then its landing record. The lookup reads in the
//! opposite order: the registry and the landing record first, then the
//! landed record, then the resume record. A lookup that finds no slot and no
//! landing record then finds the landed record of a landing that ended in
//! between. [`super::claim`] reads again under a claim of the id, so the
//! answer still holds at `Begin`.

use log::error;
use qconvoy_proto::id::MessageId;
use qconvoy_proto::receiver::{Elsewhere, LandedRecord, OfferRecords, StagedRecord};

use super::registry::{Registry, SessionNo};
use crate::clock::now_ms;
use crate::records::Records;
use crate::staging::prefix_intact;

/// The records of `id`, offered with `size` to session `me`. `full` reports
/// whether the landed-record cap is reached; it is called only for an id not
/// landed. `free_bytes` is `u64::MAX`; [`super::claim`] sets it.
pub(super) fn offer_records(
    records: &Records,
    registry: &Registry,
    me: SessionNo,
    id: MessageId,
    size: u64,
    full: &dyn Fn() -> bool,
) -> OfferRecords {
    read(records, registry, me, id, size, full, &|| {})
}

/// [`offer_records`], calling `between` after the registry and landing-record
/// reads and before the landed-record read.
fn read(
    records: &Records,
    registry: &Registry,
    me: SessionNo,
    id: MessageId,
    size: u64,
    full: &dyn Fn() -> bool,
    between: &dyn Fn(),
) -> OfferRecords {
    let elsewhere = registry.elsewhere(id, me);
    let intent = records.has_intent(id);
    between();
    let landed = match records.landed_with_hash(id) {
        Ok(entry) => entry.map(|(e, hash)| LandedRecord {
            size: e.size,
            landed_name: e.landed_name,
            hash,
        }),
        Err(c) => {
            // A size that cannot match answers ID_CONFLICT, so an id whose
            // landed record is unreadable never lands a second time.
            error!("corrupt landed record {}", c.0.display());
            Some(LandedRecord {
                size: size.wrapping_add(1),
                landed_name: String::new(),
                hash: [0; 32],
            })
        }
    };
    let staged = records
        .resume(id)
        .filter(|_| prefix_intact(records, id))
        .map(|r| StagedRecord {
            size: r.size,
            confirmed_chunks: r.confirmed,
        });
    let landed_full = landed.is_none() && full();
    // A landing record without a landed record: a placement not yet
    // recorded, answered IN_PROGRESS until the landing thread records it.
    let elsewhere = match elsewhere {
        Elsewhere::None if landed.is_none() && intent => Elsewhere::Landing,
        other => other,
    };
    OfferRecords {
        now_unix_ms: now_ms(),
        landed,
        staged,
        elsewhere,
        free_bytes: u64::MAX,
        landed_full,
    }
}

#[cfg(test)]
#[path = "lookup_tests.rs"]
mod tests;
