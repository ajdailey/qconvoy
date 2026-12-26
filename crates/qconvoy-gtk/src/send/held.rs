//! Rows removed from the Send table and not yet released.

use gtk4::prelude::*;
use gtk4::{gio, glib};

/// One removal's rows.
enum Held {
    /// The store the table showed before Remove of every row.
    Store(gio::ListStore),
    /// The rows a partial removal took out, moved here without a copy.
    Rows(Vec<glib::Object>),
}

impl Held {
    fn len(&self) -> u32 {
        match self {
            Held::Store(s) => s.n_items(),
            Held::Rows(r) => u32::try_from(r.len()).unwrap_or(u32::MAX),
        }
    }

    /// Drops up to `max` rows, last first.
    fn drop_last(&mut self, max: u32) {
        match self {
            Held::Store(s) => {
                let n = s.n_items();
                let k = n.min(max);
                s.splice(n.saturating_sub(k), k, &[] as &[glib::Object]);
            }
            Held::Rows(r) => {
                let max = usize::try_from(max).unwrap_or(usize::MAX);
                r.truncate(r.len().saturating_sub(max));
            }
        }
    }
}

/// The removals waiting for release, newest last.
#[derive(Default)]
pub struct HeldRows(Vec<Held>);

impl HeldRows {
    /// Holds a store the table no longer shows; true when none were held.
    pub fn push_store(&mut self, store: gio::ListStore) -> bool {
        self.push(Held::Store(store))
    }

    /// Holds rows removed from the table; true when none were held.
    pub fn push_rows(&mut self, rows: Vec<glib::Object>) -> bool {
        !rows.is_empty() && self.push(Held::Rows(rows))
    }

    fn push(&mut self, held: Held) -> bool {
        self.0.push(held);
        self.0.len() == 1
    }

    /// Drops up to `max` rows of the newest removal; true while rows remain.
    pub fn release(&mut self, max: u32) -> bool {
        if let Some(last) = self.0.last_mut() {
            last.drop_last(max);
        }
        self.0.retain(|h| h.len() > 0);
        !self.0.is_empty()
    }

    /// The rows held.
    pub fn count(&self) -> u32 {
        self.0.iter().fold(0u32, |n, h| n.saturating_add(h.len()))
    }
}
