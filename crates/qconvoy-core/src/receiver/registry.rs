//! Which session holds each id, and the staging file it writes.
//!
//! A session writes its staging file only while it is the slot's owner, under
//! the slot lock. [`Registry::claim`] and [`Registry::displace`] make the new
//! session the owner under that lock, so the displaced session has stopped
//! writing before the new one sends `ACCEPT`. Neither takes a slot that is
//! landing, and [`Registry::discard`] removes staged data only for its owner,
//! so no session changes or removes a staging file a landing holds.
//!
//! The slot lock is held across staging I/O: `Staging::begin`, each chunk
//! write, the wait for the previous sync when the next is due every 2048
//! chunks, the close of a staging file, which waits for its sync in flight,
//! the cut of its unconfirmed tail before an offer's space is reserved,
//! one catch-up hashing slice (8 MiB), and the removal of a staging file and
//! its resume record in [`Registry::discard`]. This is a recorded exception
//! to "no lock across I/O": the lock orders the writing session against a
//! session displacing it on the same id, which displacement requires. Only
//! sessions of one id contend for a slot, and a displacing session waits for
//! at most one such operation.
//!
//! Lock order: the registry map, then a slot. The map lock is never held
//! across I/O, and no code takes it while holding a slot lock. The totals of
//! [`super::space`] are locked last and never across I/O.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use qconvoy_proto::id::MessageId;
use qconvoy_proto::receiver::Elsewhere;

use crate::staging::Staging;

/// A session's number, unique within one receiver.
pub type SessionNo = u64;

/// The state of one id held by a session or by the landing thread.
pub struct SlotState {
    /// The session that may write the staging file.
    pub owner: SessionNo,
    /// True from `DIGEST` until the landing thread finishes.
    pub landing: bool,
    /// The open staging file while the owner transfers.
    pub staging: Option<Staging>,
}

/// One id's slot.
pub type Slot = Arc<Mutex<SlotState>>;

/// Locks a slot, recovering from a poisoned lock.
pub fn lock(slot: &Slot) -> MutexGuard<'_, SlotState> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A session's hold on a slot. Dropping it closes the session's staging file,
/// which releases its reserved space, also when the session thread panics.
pub struct Held {
    slot: Slot,
    me: SessionNo,
}

impl Held {
    /// `slot`, claimed by `me`.
    pub fn new(slot: Slot, me: SessionNo) -> Held {
        Held { slot, me }
    }

    /// Locks the slot.
    pub fn lock(&self) -> MutexGuard<'_, SlotState> {
        lock(&self.slot)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let mut state = self.lock();
        if state.owner == self.me && !state.landing {
            state.staging = None;
        }
    }
}

/// The slots of every id in flight.
#[derive(Default)]
pub struct Registry {
    slots: Mutex<HashMap<MessageId, Slot>>,
}

impl Registry {
    fn map(&self) -> MutexGuard<'_, HashMap<MessageId, Slot>> {
        self.slots.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What sessions other than `me` are doing with `id`.
    pub fn elsewhere(&self, id: MessageId, me: SessionNo) -> Elsewhere {
        let Some(slot) = self.get(id) else {
            return Elsewhere::None;
        };
        let state = lock(&slot);
        if state.landing {
            Elsewhere::Landing
        } else if state.owner != me {
            Elsewhere::Transferring
        } else {
            Elsewhere::None
        }
    }

    /// The slot of `id`, if any.
    pub fn get(&self, id: MessageId) -> Option<Slot> {
        self.map().get(&id).cloned()
    }

    /// Bytes the open transfer of `id` still has to write, 0 without one.
    pub fn unwritten(&self, id: MessageId) -> u64 {
        self.get(id)
            .and_then(|slot| lock(&slot).staging.as_ref().map(Staging::unwritten))
            .unwrap_or(0)
    }

    /// Makes `me` the owner of `id`, closing the previous owner's staging
    /// file. Does nothing while `id` is landing.
    pub fn displace(&self, id: MessageId, me: SessionNo) {
        if let Some(slot) = self.get(id) {
            let mut state = lock(&slot);
            if !state.landing {
                state.owner = me;
                state.staging = None;
            }
        }
    }

    /// The slot of `id`, created if absent, with `me` as its owner; taking it
    /// from another owner closes that owner's staging file. `None`, changing
    /// nothing, while `id` is landing.
    pub fn claim(&self, id: MessageId, me: SessionNo) -> Option<Slot> {
        loop {
            let slot = self.entry(id, me);
            {
                let mut state = lock(&slot);
                if state.landing {
                    return None;
                }
                if state.owner != me {
                    state.owner = me;
                    state.staging = None;
                }
            }
            // Its previous owner can remove the slot between the map read and
            // the claim; claim the slot that replaced it.
            if self.map().get(&id).is_some_and(|s| Arc::ptr_eq(s, &slot)) {
                return Some(slot);
            }
        }
    }

    /// Runs `discard` holding the slot of `id` as `me`, then removes the
    /// slot. Returns false, running nothing, when `id` has no slot, another
    /// session owns it or it is landing.
    pub fn discard(&self, id: MessageId, me: SessionNo, discard: impl FnOnce()) -> bool {
        let Some(slot) = self.get(id) else {
            return false;
        };
        {
            let state = lock(&slot);
            if state.landing || state.owner != me {
                return false;
            }
            discard();
        }
        self.release(id, me);
        true
    }

    /// The slot of `id`, created with owner `me` if absent.
    fn entry(&self, id: MessageId, me: SessionNo) -> Slot {
        self.map()
            .entry(id)
            .or_insert_with(|| {
                Arc::new(Mutex::new(SlotState {
                    owner: me,
                    landing: false,
                    staging: None,
                }))
            })
            .clone()
    }

    /// Removes the slot of `id` when `me` owns it and it is not landing.
    pub fn release(&self, id: MessageId, me: SessionNo) -> bool {
        let mut map = self.map();
        let owned = map.get(&id).is_some_and(|slot| {
            let state = lock(slot);
            state.owner == me && !state.landing
        });
        if owned {
            map.remove(&id);
        }
        owned
    }

    /// Removes the slot of `id` after its landing.
    pub fn finish_landing(&self, id: MessageId) {
        self.map().remove(&id);
    }

    /// True when `id` has a slot.
    pub fn holds(&self, id: MessageId) -> bool {
        self.map().contains_key(&id)
    }
}
