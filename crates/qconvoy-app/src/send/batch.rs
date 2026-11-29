//! A running send: N session workers taking the topmost Queued row.
//!
//! The controller keeps [`Shared::queue`] equal to the Queued rows in table
//! order, so a move or an added row changes what a free session takes next.
//! A session claims a row under the lock, delivers it on the row's own
//! [`Run`], and posts the claim, progress and outcome. Cancel of one row
//! removes it from the queue or cancels its run; the lock is never held
//! across a delivery.

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use qconvoy_core::sender::Item;
use qconvoy_core::workers::SpawnError;
use qconvoy_proto::key::Psk;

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
}

/// What every session of a batch delivers with.
struct Config {
    seq: u64,
    peer: String,
    psk: Psk,
    outbox: PathBuf,
}

/// One running send.
pub(crate) struct Batch {
    /// Generation; messages of an older batch are dropped.
    pub seq: u64,
    /// Sessions not yet ended.
    pub live: usize,
    shared: Arc<Mutex<Shared>>,
    run: Run,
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
            active: BTreeMap::new(),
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

    /// Replaces the queue with the Queued rows, in table order.
    pub fn set_queue(&self, queue: Vec<(RowId, Item)>) {
        lock(&self.shared).queue = queue.into();
    }

    /// Cancels the row `id` whether it is queued or in transfer.
    pub fn cancel_row(&self, id: RowId) {
        let mut s = lock(&self.shared);
        s.queue.retain(|(q, _)| *q != id);
        if let Some(run) = s.active.get(&id) {
            run.cancel();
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
        let Some((id, item)) = s.queue.pop_front() else {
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
                let due = matches!(p, Progress::Retrying(_))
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
