//! Free space on the staging file system, less what accepted transfers still
//! have to write: the rest of each file, and [`RECORDS`] for each transfer.
//!
//! [`Space::measure`] reads the totals, then queries the disk with no lock
//! held. [`Space::reserve`] compares and reserves in one step under the lock,
//! and subtracts every byte granted since the measurement, so two offers
//! never both take the last space. A chunk written between the two reads
//! counts twice, which only makes the answer stricter.

use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use log::warn;

/// Queries the bytes available to this process.
type Query = Box<dyn Fn() -> io::Result<u64> + Send + Sync>;

/// What a transfer writes besides the file, in blocks of 4 KiB: the resume
/// record and the landing record, each replaced through a second file, an entry
/// in the landed log, the unused end of the file's last block, and two blocks
/// for growth of the folders.
const RECORDS: u64 = 8 * 4096;

/// `u128`, so sums of peer-supplied `u64` sizes do not reach the limit.
#[derive(Debug, Default, Clone, Copy)]
struct Totals {
    /// Bytes the reservations held now still have to write.
    promised: u128,
    /// Reservations held now.
    held: u64,
    /// Bytes reserved since start, released ones included.
    granted: u128,
    /// Reservations made since start.
    grants: u64,
}

/// The free space of one receiver and the bytes reserved from it.
pub struct Space {
    query: Query,
    totals: Arc<Mutex<Totals>>,
    /// [`RECORDS`], or 0 in tests that count file bytes only.
    records: u64,
}

/// Free space at one moment, with the totals read just before it.
#[derive(Debug, Clone, Copy)]
pub struct Measured {
    /// `None` when the query failed; any size then fits.
    free: Option<u64>,
    totals: Totals,
    records: u64,
}

impl Measured {
    /// Bytes of a file an offer can still take, `u64::MAX` when the free space is
    /// unknown. `own` is what the offered id's transfer on another session
    /// still has to write; beginning the offer ends that transfer.
    pub fn left(&self, own: u64) -> u64 {
        self.left_of(
            self.totals.promised.saturating_sub(own.into()),
            self.totals.held.saturating_sub(u64::from(own > 0)),
        )
    }

    /// `held` other transfers have `promised` bytes to write.
    fn left_of(&self, promised: u128, held: u64) -> u64 {
        let records = u128::from(self.records).saturating_mul(u128::from(held).saturating_add(1));
        let taken = promised.saturating_add(records);
        self.free.map_or(u64::MAX, |free| {
            u64::try_from(u128::from(free).saturating_sub(taken)).unwrap_or(u64::MAX)
        })
    }
}

impl Space {
    /// The file system of `staging`.
    pub fn of(staging: PathBuf) -> Space {
        Space::with(Box::new(move || {
            fs4::available_space(&staging)
                .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", staging.display())))
        }))
    }

    /// Free space as `query` reports it.
    pub fn with(query: Query) -> Space {
        Space {
            query,
            totals: Arc::default(),
            records: RECORDS,
        }
    }

    /// [`Self::with`], counting the bytes of files only.
    #[cfg(test)]
    pub fn files_only(query: Query) -> Space {
        Space {
            records: 0,
            ..Space::with(query)
        }
    }

    /// The free space now. A failed query is logged and any size fits, so a
    /// transfer fails as `STAGING_FAILED` only if the disk is full.
    pub fn measure(&self) -> Measured {
        let totals = *lock(&self.totals);
        let free = (self.query)()
            .inspect_err(|e| warn!("free space of {e}"))
            .ok();
        Measured {
            free,
            totals,
            records: self.records,
        }
    }

    /// Reserves `bytes` and the records of the transfer, or returns the bytes
    /// left, fewer than `bytes`, when they do not fit. No bytes always fit: the
    /// file is empty or staged whole.
    pub fn reserve(&self, measured: &Measured, bytes: u64) -> Result<Reservation, u64> {
        let mut now = lock(&self.totals);
        let then = &measured.totals;
        let since = now.granted.saturating_sub(then.granted);
        let grants = now.grants.saturating_sub(then.grants);
        let left = measured.left_of(
            then.promised.saturating_add(since),
            then.held.saturating_add(grants),
        );
        if bytes > left {
            return Err(left);
        }
        now.promised = now.promised.saturating_add(bytes.into());
        now.held = now.held.saturating_add(1);
        now.granted = now.granted.saturating_add(bytes.into());
        now.grants = now.grants.saturating_add(1);
        drop(now);
        Ok(Reservation {
            totals: Arc::clone(&self.totals),
            left: bytes,
        })
    }

    /// Bytes the reservations held now still have to write.
    #[cfg(test)]
    pub fn promised(&self) -> u128 {
        lock(&self.totals).promised
    }
}

/// The bytes one accepted transfer still has to write, released on drop.
pub struct Reservation {
    totals: Arc<Mutex<Totals>>,
    left: u64,
}

impl Reservation {
    /// Lowers the reservation by `bytes` written.
    pub fn wrote(&mut self, bytes: u64) {
        let bytes = bytes.min(self.left);
        self.left = self.left.saturating_sub(bytes);
        let mut now = lock(&self.totals);
        now.promised = now.promised.saturating_sub(bytes.into());
    }

    /// Bytes not written yet.
    pub fn left(&self) -> u64 {
        self.left
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        self.wrote(self.left);
        let mut now = lock(&self.totals);
        now.held = now.held.saturating_sub(1);
    }
}

fn lock(totals: &Mutex<Totals>) -> MutexGuard<'_, Totals> {
    totals.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
#[path = "space_tests.rs"]
mod tests;
