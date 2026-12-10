//! A running send: N session workers taking the topmost Queued row.
//!
//! The controller keeps [`Shared::queue`] equal to the Queued rows in table
//! order, so a move or an added row changes what a free session takes next.
//! A session claims a row under the lock, delivers it on the row's own
//! [`Run`], and posts the claim, progress and outcome. A claimed row never
//! returns to the queue: the controller's Queued rows lag a claim until its
//! message arrives, so [`Batch::set_queue`] drops every row this batch has
//! claimed. Cancel of one row removes it from the queue or cancels its run;
//! the lock is never held across a delivery.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use qconvoy_core::sender::Item;
use qconvoy_core::workers::SpawnError;
use qconvoy_proto::key::Psk;

use crate::connection::Connection;
use crate::dispatch::Dispatcher;
use crate::send::SendMsg;
use crate::send::engine::{Delivery, Progress, SendEngine};
use crate::send::table::RowId;
use crate::tasks::{Run, Runs, Site, Tasks};

/// Shortest gap between two progress messages of one row.
const PROGRESS_GAP: Duration = Duration::from_millis(100);

#[derive(Default)]
struct Shared {
    queue: VecDeque<(RowId, Item)>,
    active: BTreeMap<RowId, Run>,
    /// Every row a session of this batch has taken from the queue.
    claimed: BTreeSet<RowId>,
}

/// What every session of a batch delivers with.
struct Config {
    seq: u64,
    peer: String,
    psk: Psk,
    outbox: PathBuf,
}

/// A delivery waiting to retry.
pub(crate) struct Wait {
    pub row: RowId,
    /// The status line while it waits.
    pub status: String,
    /// Reading the source failed, not the connection.
    pub source: bool,
}

/// One running send.
pub(crate) struct Batch {
    /// Generation; messages of an older batch are dropped.
    pub seq: u64,
    /// Sessions not yet ended.
    pub live: usize,
    /// The last progress of a delivery left its session established.
    pub connected: bool,
    /// A delivery that waits to retry after a lost connection or a failed
    /// source read; cleared when an attempt starts or that row is canceled.
    pub waiting: Option<Wait>,
    /// A delivery connected or landed.
    pub ever_connected: bool,
    /// A row failed or ended with its outcome unknown.
    pub failed: bool,
    /// Cancel stopped the batch.
    pub canceled: bool,
    shared: Arc<Mutex<Shared>>,
    run: Run,
}

impl Shared {
    fn set_queue(&mut self, queue: Vec<(RowId, Item)>) {
        let claimed = &self.claimed;
        self.queue = queue
            .into_iter()
            .filter(|(id, _)| !claimed.contains(id))
            .collect();
    }

    fn claim(&mut self) -> Option<(RowId, Item)> {
        let next = self.queue.pop_front()?;
        self.claimed.insert(next.0);
        Some(next)
    }
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Batch {
    /// Starts `sessions` session workers over `queue`.
    pub fn start(
        tasks: &Tasks<SendMsg>,
        engine: &Arc<dyn SendEngine>,
        seq: u64,
        (peer, psk, outbox): (String, Psk, PathBuf),
        sessions: usize,
        queue: Vec<(RowId, Item)>,
    ) -> Result<Batch, SpawnError> {
        let run = tasks.run()?;
        let shared = Arc::new(Mutex::new(Shared {
            queue: queue.into(),
            ..Shared::default()
        }));
        let config = Arc::new(Config {
            seq,
            peer,
            psk,
            outbox,
        });
        let mut batch = Batch {
            seq,
            live: 0,
            connected: false,
            waiting: None,
            ever_connected: false,
            failed: false,
            canceled: false,
            shared,
            run,
        };
        for _ in 0..sessions.max(1) {
            let shared = Arc::clone(&batch.shared);
            let engine = Arc::clone(engine);
            let config = Arc::clone(&config);
            let runs = tasks.runs();
            let post = tasks.poster();
            let token = batch.run.token().clone();
            let started = tasks.start(Site::SendSession, Some(token), move |token| {
                while !token.is_canceled() {
                    if !deliver_next(&shared, engine.as_ref(), &config, &runs, &post) {
                        break;
                    }
                }
                Some(SendMsg::SessionEnded { seq: config.seq })
            });
            match started {
                Ok(()) => batch.live = batch.live.saturating_add(1),
                Err(e) if batch.live == 0 => return Err(e),
                Err(_) => break,
            }
        }
        Ok(batch)
    }

    /// Replaces the queue with the Queued rows, in table order, leaving out
    /// every row already claimed.
    pub fn set_queue(&self, queue: Vec<(RowId, Item)>) {
        lock(&self.shared).set_queue(queue);
    }

    /// Cancels the row `id` whether it is queued or in transfer.
    pub fn cancel_row(&self, id: RowId) {
        let mut s = lock(&self.shared);
        s.queue.retain(|(q, _)| *q != id);
        if let Some(run) = s.active.get(&id) {
            run.cancel();
        }
    }

    /// The indicator state once the batch ended: Failed when no delivery
    /// connected and a row failed, otherwise Idle.
    pub fn result(&self) -> Connection {
        if !self.canceled && !self.ever_connected && self.failed {
            Connection::Failed
        } else {
            Connection::Idle
        }
    }

    /// Cancels every session and every row in transfer.
    pub fn cancel(&self) {
        self.run.cancel();
        let mut s = lock(&self.shared);
        s.queue.clear();
        s.active.values().for_each(Run::cancel);
    }
}

/// Claims and delivers the topmost queued row; false when none is left.
fn deliver_next(
    shared: &Mutex<Shared>,
    engine: &dyn SendEngine,
    config: &Config,
    runs: &Runs,
    post: &Arc<dyn Dispatcher<SendMsg>>,
) -> bool {
    let claimed = {
        let mut s = lock(shared);
        let Some((id, item)) = s.claim() else {
            return false;
        };
        match runs.run() {
            Ok(run) => {
                let token = run.workers().clone();
                s.active.insert(id, run);
                Some((id, item, token))
            }
            Err(_) => None,
        }
    };
    let Some((id, item, workers)) = claimed else {
        return false;
    };
    let seq = config.seq;
    post.post(SendMsg::Claimed { seq, id });
    let progress_post = Arc::new(Mutex::new((None::<Instant>, None::<Progress>)));
    let outcome = {
        let last = Arc::clone(&progress_post);
        let poster = Arc::clone(post);
        let job = Delivery {
            peer: &config.peer,
            psk: &config.psk,
            item: &item,
            outbox: &config.outbox,
        };
        engine.deliver(
            &job,
            &workers,
            Arc::new(move |p: Progress| {
                let mut l = last.lock().unwrap_or_else(PoisonError::into_inner);
                let due = !matches!(p, Progress::Done(_))
                    || l.0.is_none_or(|t| t.elapsed() >= PROGRESS_GAP);
                if due {
                    l.0 = Some(Instant::now());
                    poster.post(SendMsg::Progress {
                        seq,
                        id,
                        progress: p,
                    });
                } else {
                    l.1 = Some(p);
                }
            }),
        )
    };
    let held = progress_post
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .1
        .take();
    if let Some(p) = held {
        post.post(SendMsg::Progress {
            seq,
            id,
            progress: p,
        });
    }
    lock(shared).active.remove(&id);
    post.post(SendMsg::Finished { seq, id, outcome });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::item;

    #[test]
    fn a_claimed_row_never_returns_to_the_queue() {
        let mut s = Shared::default();
        s.set_queue(vec![(RowId(1), item("a")), (RowId(2), item("b"))]);
        assert_eq!(s.claim().map(|(id, _)| id), Some(RowId(1)));
        // The controller still lists row 1 as Queued until Claimed arrives.
        s.set_queue(vec![(RowId(1), item("a")), (RowId(2), item("b"))]);
        assert_eq!(s.claim().map(|(id, _)| id), Some(RowId(2)));
        s.set_queue(vec![(RowId(2), item("b"))]);
        assert!(s.claim().is_none());
    }
}
