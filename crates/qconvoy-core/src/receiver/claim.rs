//! The records an `OFFER` is resolved with, read again under a claim of the
//! id when they begin a transfer.
//!
//! A lookup alone does not hold until `Begin`: another session's landing can
//! start or end in between, and an offer resolved from the earlier read then
//! displaces a landing or lands the id a second time. [`offer_records`]
//! claims the id before the offer is resolved and reads its records again
//! with the claim held. [`Registry::claim`] refuses a landing id, answered
//! `IN_PROGRESS`. A claim that finds no slot comes after any landing's
//! removal of its slot, which follows its landed record, so the second read
//! finds that record. While this session owns the slot, no landing of the id
//! starts. The claim stays in the registry until `Begin`, or is released when
//! the second read no longer begins a transfer.

use qconvoy_proto::id::MessageId;
use qconvoy_proto::receiver::{Elsewhere, OfferRecords};

use super::lookup;
use super::registry::{Registry, SessionNo};
use crate::records::Records;

/// The records of `id` offered with `size` to session `me`, with the id
/// claimed for `me` when they begin a transfer. `begins` reports whether
/// records begin a transfer; `full` is as for [`lookup::offer_records`].
pub(super) fn offer_records(
    records: &Records,
    registry: &Registry,
    me: SessionNo,
    id: MessageId,
    size: u64,
    begins: &dyn Fn(&OfferRecords) -> bool,
    full: &dyn Fn() -> bool,
) -> OfferRecords {
    read(records, registry, me, id, size, begins, full, &|| {})
}

/// [`offer_records`], calling `between` after the first read and before the
/// claim.
#[allow(clippy::too_many_arguments, reason = "the test seam of offer_records")]
fn read(
    records: &Records,
    registry: &Registry,
    me: SessionNo,
    id: MessageId,
    size: u64,
    begins: &dyn Fn(&OfferRecords) -> bool,
    full: &dyn Fn() -> bool,
    between: &dyn Fn(),
) -> OfferRecords {
    let found = lookup::offer_records(records, registry, me, id, size, full);
    if !begins(&found) {
        return found;
    }
    between();
    if registry.claim(id, me).is_none() {
        return OfferRecords {
            elsewhere: Elsewhere::Landing,
            ..found
        };
    }
    let found = lookup::offer_records(records, registry, me, id, size, full);
    if !begins(&found) {
        registry.release(id, me);
    }
    found
}

#[cfg(test)]
#[path = "claim_tests.rs"]
mod tests;
