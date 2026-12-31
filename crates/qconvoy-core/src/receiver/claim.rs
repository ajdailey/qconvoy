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
//!
//! With the claim held, the staged bytes past the confirmed prefix are cut,
//! which `Begin` would do, then the free space is measured and the bytes the
//! transfer still has to write are reserved ([`super::space`]). Cutting first
//! frees what those bytes really occupy, so the offer needs no credit for
//! them. A refused offer keeps its confirmed prefix.

use log::debug;
use qconvoy_proto::id::MessageId;
use qconvoy_proto::limits::{CHUNK_SIZE, chunk_count};
use qconvoy_proto::receiver::{Elsewhere, OfferRecords};

use super::lookup;
use super::registry::{Registry, SessionNo, Slot, lock};
use super::space::{Reservation, Space};
use crate::records::Records;
use crate::staging;

/// The records of `id` offered with `size` to session `me`, with the id
/// claimed for `me` and its space reserved when they begin a transfer.
/// `remaining` returns the bytes a transfer begun from records still has to
/// write, `None` when they begin none; `full` is as for
/// [`lookup::offer_records`].
#[allow(clippy::too_many_arguments, reason = "each is one input of the claim")]
pub(super) fn offer_records(
    records: &Records,
    registry: &Registry,
    me: SessionNo,
    id: MessageId,
    size: u64,
    space: &Space,
    remaining: &dyn Fn(&OfferRecords) -> Option<u64>,
    full: &dyn Fn() -> bool,
) -> (OfferRecords, Option<Reservation>) {
    read(
        records,
        registry,
        me,
        id,
        size,
        space,
        remaining,
        full,
        &|| {},
    )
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
    space: &Space,
    remaining: &dyn Fn(&OfferRecords) -> Option<u64>,
    full: &dyn Fn() -> bool,
    between: &dyn Fn(),
) -> (OfferRecords, Option<Reservation>) {
    let own = registry.unwritten(id);
    let left = space.measure().left(own);
    let mut found = lookup::offer_records(records, registry, me, id, size, full);
    // The file length can exceed what the tail occupies; this read only
    // decides whether to claim the id.
    let tail = confirmed_len(&found, size).map_or(0, |len| staging::len_past(records, id, len));
    found.free_bytes = left.saturating_add(tail);
    if remaining(&found).is_none() {
        return (found, None);
    }
    between();
    let Some(slot) = registry.claim(id, me) else {
        let elsewhere = Elsewhere::Landing;
        return (OfferRecords { elsewhere, ..found }, None);
    };
    let mut found = lookup::offer_records(records, registry, me, id, size, full);
    let reserved = remaining(&found).and_then(|bytes| {
        if let Some(len) = confirmed_len(&found, size) {
            cut_tail(records, &slot, me, id, len);
        }
        space
            .reserve(&space.measure(), bytes)
            // Less than `bytes`, so the offer resolves to INSUFFICIENT_SPACE.
            .map_err(|left| found.free_bytes = left)
            .ok()
    });
    if reserved.is_none() {
        registry.release(id, me);
    }
    (found, reserved)
}

/// Length of the confirmed prefix that an offer of `size` resumes, `None`
/// when it resumes nothing.
fn confirmed_len(found: &OfferRecords, size: u64) -> Option<u64> {
    found
        .staged
        .filter(|s| s.size == size && s.confirmed_chunks <= chunk_count(size))
        .map(|s| s.confirmed_chunks.saturating_mul(CHUNK_SIZE).min(size))
}

/// Cuts the staging file of `id` to `len` while `me` owns the slot and no
/// transfer has the file open. A failure frees nothing and is logged.
fn cut_tail(records: &Records, slot: &Slot, me: SessionNo, id: MessageId, len: u64) {
    let state = lock(slot);
    if state.owner != me || state.landing || state.staging.is_some() {
        return;
    }
    if let Err(e) = staging::cut(records, id, len) {
        debug!("cannot cut the staging file of {id}: {e}");
    }
}

#[cfg(test)]
#[path = "claim_tests.rs"]
mod tests;
