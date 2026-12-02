//! The sender: delivers a list of files over one or more sessions, retrying
//! each under its message id until it lands, fails or the retry time runs out.

use std::cell::Cell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use log::{debug, info, warn};
use qconvoy_proto::key::Psk;
use qconvoy_proto::sender::{Failure, Outcome};

use crate::cancel::CancelToken;
use crate::escape::escape;
use crate::source::FileId;
use crate::workers::Workers;
use window::{RetryWindow, Seen, Verdict};

mod collect;
mod link;
mod outbox;
mod window;

pub use collect::{collect, default_outbox, named_item};
pub use link::{Attempt, Link, LinkError, describe_code, describe_end, hash_file};
pub use outbox::Outbox;

/// First wait before a reconnect; doubled on each failure up to [`MAX_BACKOFF`].
pub const FIRST_BACKOFF: Duration = Duration::from_secs(1);
/// Longest wait between attempts.
pub const MAX_BACKOFF: Duration = Duration::from_secs(60);

/// Sender settings.
#[derive(Debug, Clone)]
pub struct SenderSettings {
    /// Receiver address, `host:port`.
    pub peer: String,
    /// Parallel sessions.
    pub sessions: usize,
    /// How long one file is retried without progress before it is reported.
    pub retry_for: Duration,
    /// Directory keeping pending message ids across sender restarts.
    pub outbox_dir: Option<PathBuf>,
}

/// A file to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// Source path.
    pub path: PathBuf,
    /// Offered name: one path component.
    pub name: String,
    /// The identity of the file chosen; a delivery opens the path only while
    /// it still names this file.
    pub file: FileId,
}

impl Item {
    /// The regular file at `path`, offered as `name`. A link at `path` is not
    /// followed and is an error.
    pub fn new(path: PathBuf, name: String) -> std::io::Result<Item> {
        let file = crate::source::identify(&path)?;
        Ok(Item { path, name, file })
    }
}

/// The final state of one item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemOutcome {
    /// Landed under this name, escaped for display.
    Landed {
        /// Landed name.
        name: String,
        /// True when an earlier attempt landed it.
        earlier: bool,
    },
    /// Failed for this reason; the id is forgotten.
    Failed(String),
    /// `DIGEST` was sent and no outcome arrived; the id is kept for a later run.
    Unknown(String),
    /// Canceled before `DIGEST`; the id is kept for a later run.
    Canceled,
}

/// Progress and results, reported from the session threads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendEvent {
    /// A session for the item completed the handshake.
    Connected {
        /// Item index.
        index: usize,
    },
    /// Bytes sent so far in this attempt, and the bytes the attempt resumed past.
    Progress {
        /// Item index.
        index: usize,
        /// Bytes sent in this attempt.
        sent: u64,
        /// Bytes the receiver already held.
        resumed: u64,
    },
    /// An attempt ended and the item is retried after `wait`.
    Retrying {
        /// Item index.
        index: usize,
        /// Why.
        reason: String,
        /// Wait before the next attempt.
        wait: Duration,
        /// True when the session is still established for the next attempt.
        connected: bool,
    },
    /// The wait after [`SendEvent::Retrying`] ended and the next attempt
    /// starts.
    RetryStarted {
        /// Item index.
        index: usize,
    },
    /// The item has its final outcome.
    Finished {
        /// Item index.
        index: usize,
        /// The outcome.
        outcome: ItemOutcome,
    },
}

/// Receives [`SendEvent`]s on the session threads.
pub type OnEvent = Arc<dyn Fn(SendEvent) + Send + Sync>;

struct Shared {
    settings: SenderSettings,
    psk: Psk,
    items: Vec<Item>,
    queue: Mutex<VecDeque<usize>>,
    outbox: Outbox,
    on_event: OnEvent,
    results: mpsc::Sender<(usize, ItemOutcome)>,
}

/// Sends `items` and returns their outcomes in order. Blocks until every item
/// has an outcome or `workers` is canceled; canceled items are
/// [`ItemOutcome::Canceled`] or [`ItemOutcome::Unknown`].
pub fn send(
    settings: SenderSettings,
    psk: Psk,
    items: Vec<Item>,
    workers: &Workers,
    on_event: OnEvent,
) -> std::io::Result<Vec<ItemOutcome>> {
    let outbox = Outbox::open(settings.outbox_dir.as_deref())?;
    let count = items.len();
    let (tx, rx) = mpsc::channel();
    let sessions = settings.sessions.clamp(1, count.max(1));
    let shared = Arc::new(Shared {
        settings,
        psk,
        queue: Mutex::new((0..count).collect()),
        items,
        outbox,
        on_event,
        results: tx,
    });
    for n in 0..sessions {
        let shared = Arc::clone(&shared);
        let w = workers.clone();
        workers
            .spawn(&format!("send-{n}"), move |token| {
                session_thread(&shared, &w, &token);
            })
            .map_err(std::io::Error::other)?;
    }
    drop(shared);
    let mut outcomes = vec![ItemOutcome::Canceled; count];
    for (index, outcome) in rx {
        if let Some(slot) = outcomes.get_mut(index) {
            *slot = outcome;
        }
    }
    Ok(outcomes)
}

fn session_thread(shared: &Shared, workers: &Workers, token: &CancelToken) {
    let mut link: Option<Link> = None;
    loop {
        let next = shared
            .queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front();
        let Some(index) = next else { break };
        let outcome = if token.is_canceled() {
            ItemOutcome::Canceled
        } else {
            deliver(shared, index, &mut link, workers, token)
        };
        (shared.on_event)(SendEvent::Finished {
            index,
            outcome: outcome.clone(),
        });
        let _ = shared.results.send((index, outcome));
    }
    if let Some(l) = link {
        l.close();
    }
}

fn deliver(
    shared: &Shared,
    index: usize,
    link: &mut Option<Link>,
    workers: &Workers,
    token: &CancelToken,
) -> ItemOutcome {
    let Some(item) = shared.items.get(index) else {
        return ItemOutcome::Failed("no such item".into());
    };
    let id = match shared.outbox.id_for(&item.path) {
        Ok(id) => id,
        Err(e) => return ItemOutcome::Failed(format!("outbox: {e}")),
    };
    let mut window = RetryWindow::new(Instant::now());
    let mut wait = FIRST_BACKOFF;
    let mut unknown = false;
    loop {
        let seen = Cell::new(Seen::default());
        let reason = match attempt(shared, index, link, id, workers, token, &seen) {
            Step::Final(outcome) => {
                if !matches!(outcome, ItemOutcome::Canceled | ItemOutcome::Unknown(_)) {
                    shared.outbox.finish(&item.path);
                }
                if let ItemOutcome::Landed { name, earlier } = &outcome {
                    info!(
                        "{}: landed {id} as {name}{}",
                        crate::escape::path(&item.path),
                        if *earlier { " (earlier)" } else { "" }
                    );
                }
                return match outcome {
                    ItemOutcome::Canceled if unknown => ItemOutcome::Unknown("canceled".into()),
                    other => other,
                };
            }
            Step::Retry {
                reason,
                after_digest,
            } => {
                unknown |= after_digest;
                reason
            }
        };
        let verdict = window.failed(Instant::now(), seen.get(), wait, shared.settings.retry_for);
        if let Verdict::Retry { restarted: true } = verdict {
            wait = FIRST_BACKOFF;
        }
        if verdict == Verdict::GiveUp {
            let text = format!(
                "gave up after {:?} without progress: {reason}",
                shared.settings.retry_for
            );
            warn!("{}: {text}", crate::escape::path(&item.path));
            return if unknown {
                ItemOutcome::Unknown(text)
            } else {
                ItemOutcome::Failed(text)
            };
        }
        debug!(
            "{}: retry in {wait:?}: {reason}",
            crate::escape::path(&item.path)
        );
        (shared.on_event)(SendEvent::Retrying {
            index,
            reason,
            wait,
            connected: link.as_ref().is_some_and(Link::alive),
        });
        if token.wait(wait) {
            return if unknown {
                ItemOutcome::Unknown("canceled".into())
            } else {
                ItemOutcome::Canceled
            };
        }
        wait = wait.saturating_mul(2).min(MAX_BACKOFF);
        (shared.on_event)(SendEvent::RetryStarted { index });
    }
}

enum Step {
    Final(ItemOutcome),
    Retry { reason: String, after_digest: bool },
}

fn attempt(
    shared: &Shared,
    index: usize,
    link: &mut Option<Link>,
    id: qconvoy_proto::id::MessageId,
    workers: &Workers,
    token: &CancelToken,
    seen: &Cell<Seen>,
) -> Step {
    let Some(item) = shared.items.get(index) else {
        return Step::Final(ItemOutcome::Failed("no such item".into()));
    };
    if link.as_ref().is_none_or(|l| !l.alive()) {
        *link = None;
        match Link::connect(&shared.settings.peer, &shared.psk, token) {
            Ok(l) => {
                *link = Some(l);
                (shared.on_event)(SendEvent::Connected { index });
            }
            Err(LinkError { retry: true, text }) => {
                return Step::Retry {
                    reason: text,
                    after_digest: false,
                };
            }
            Err(LinkError { text, .. }) if token.is_canceled() => {
                debug!("{text}");
                return Step::Final(ItemOutcome::Canceled);
            }
            Err(LinkError { text, .. }) => return Step::Final(ItemOutcome::Failed(text)),
        }
    }
    let Some(l) = link.as_mut() else {
        return Step::Final(ItemOutcome::Failed("no connection".into()));
    };
    let on_event = &shared.on_event;
    let progress = |sent: u64, first: u64| {
        seen.set(Seen {
            first: Some(first),
            sent,
        });
        on_event(SendEvent::Progress {
            index,
            sent,
            resumed: first.saturating_mul(qconvoy_proto::limits::CHUNK_SIZE),
        });
    };
    let peer = l.peer();
    let result = l.deliver(id, item, workers, token, &progress);
    let end = l.end().map(|e| describe_end(&e));
    let why = |what: String| match &end {
        Some(e) => format!("{peer}: {what}: {e}"),
        None => format!("{peer}: {what}"),
    };
    match result {
        Attempt::Done(Outcome::Landed { name, earlier }) => Step::Final(ItemOutcome::Landed {
            name: escape(&name),
            earlier,
        }),
        Attempt::Done(Outcome::Failed(Failure::Refused(code))) => Step::Final(ItemOutcome::Failed(
            why(format!("refused {}", describe_code(code))),
        )),
        Attempt::Done(Outcome::Failed(Failure::Protocol(r))) => {
            Step::Final(ItemOutcome::Failed(why(format!("protocol error {r}"))))
        }
        Attempt::Done(Outcome::Retry(code)) => Step::Retry {
            reason: why(code.map_or("no reply".into(), describe_code)),
            after_digest: false,
        },
        Attempt::Done(Outcome::Unknown(code)) => Step::Retry {
            reason: why(format!(
                "outcome unknown ({})",
                code.map_or("no reply".into(), describe_code)
            )),
            after_digest: true,
        },
        Attempt::Canceled => Step::Final(ItemOutcome::Canceled),
        Attempt::CanceledUnknown => {
            *link = None;
            Step::Final(ItemOutcome::Unknown("canceled after DIGEST".into()))
        }
        Attempt::SourceChanged(text) => Step::Retry {
            reason: text,
            after_digest: false,
        },
        Attempt::Unusable(text) => Step::Final(ItemOutcome::Failed(text)),
    }
}

/// The offered name for `path`: its final component.
pub fn offered_name(path: &Path) -> Option<String> {
    path.file_name()?.to_str().map(str::to_string)
}
