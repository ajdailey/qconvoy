//! The sender: delivers a list of files over one or more sessions, retrying
//! each under its message id until it lands, fails or the retry time runs out.

use std::cell::Cell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use log::{debug, info, warn};
use qconvoy_proto::id::MessageId;
use qconvoy_proto::key::Psk;
use qconvoy_proto::sender::{Failure, Outcome};

use crate::cancel::CancelToken;
use crate::escape::escape;
use crate::source::{self, FileId, Stamp};
use crate::workers::Workers;
use window::{RetryWindow, Seen, Verdict};

mod collect;
mod describe;
mod link;
mod outbox;
mod verify;
mod window;

pub use collect::{collect, default_outbox, named_item};
use describe::{CANCELED_EARLIER_UNCONFIRMED, CANCELED_UNCONFIRMED, Why};
pub use describe::{describe_code, describe_end, describe_refusal};
pub use link::{Attempt, Link, LinkError, hash_file};
pub use outbox::{Outbox, Pending};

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
    /// Remove each landed source through [`source::remove_sent`]. The outbox
    /// keeps the landed id until the removal succeeds, and a later send of
    /// the unchanged file retries the removal without sending it.
    pub remove_landed: bool,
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

/// The final state of one item. A reason names the operation that failed
/// and never the item's path, which the caller shows beside it.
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
        /// Why, without the item's path.
        reason: String,
        /// Wait before the next attempt.
        wait: Duration,
        /// True when the session is still established for the next attempt.
        connected: bool,
        /// True when reading the source file failed, not the connection or
        /// the receiver.
        source: bool,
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
    clock: Clock,
}

/// The time the retry limit counts in.
pub type Clock = Arc<dyn Fn() -> Instant + Send + Sync>;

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
    let clock = Arc::new(Instant::now);
    send_with_clock(settings, psk, items, workers, on_event, clock)
}

/// [`send`], with the retry limit counted in the time of `clock`.
pub fn send_with_clock(
    settings: SenderSettings,
    psk: Psk,
    items: Vec<Item>,
    workers: &Workers,
    on_event: OnEvent,
    clock: Clock,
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
        clock,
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
    let mut window = RetryWindow::new((shared.clock)());
    let mut wait = FIRST_BACKOFF;
    let mut unknown = false;
    let mut pending: Option<Pending> = None;
    loop {
        let seen = Cell::new(Seen::default());
        let step = match &pending {
            Some(p) => attempt(shared, index, link, p.id, workers, token, &seen),
            None => match pend(shared, item) {
                Ok(Pending {
                    id,
                    landed: Some(name),
                }) => {
                    let outcome = ItemOutcome::Landed {
                        name: name.clone(),
                        earlier: true,
                    };
                    return settle_landed(shared, item, id, &name, outcome, None);
                }
                Ok(p) => {
                    pending = Some(p);
                    continue;
                }
                Err(step) => step,
            },
        };
        let (reason, source) = match step {
            Step::Final(outcome, sent) => {
                return match (outcome, pending) {
                    (ItemOutcome::Landed { name, earlier }, Some(p)) => {
                        info!(
                            "{}: landed {} as {name}{}",
                            crate::escape::path(&item.path),
                            p.id,
                            if earlier { " (earlier)" } else { "" }
                        );
                        let outcome = ItemOutcome::Landed {
                            name: name.clone(),
                            earlier,
                        };
                        settle_landed(shared, item, p.id, &name, outcome, sent)
                    }
                    (ItemOutcome::Canceled, _) if unknown => {
                        ItemOutcome::Unknown(CANCELED_EARLIER_UNCONFIRMED.into())
                    }
                    (outcome @ (ItemOutcome::Canceled | ItemOutcome::Unknown(_)), _) => outcome,
                    (outcome, _) => {
                        shared.outbox.finish(&item.path);
                        outcome
                    }
                };
            }
            Step::Retry {
                reason,
                after_digest,
                source,
            } => {
                unknown |= after_digest;
                (reason, source)
            }
        };
        let verdict = window.failed(
            (shared.clock)(),
            seen.get(),
            wait,
            shared.settings.retry_for,
        );
        if let Verdict::Retry { restarted: true } = verdict {
            wait = FIRST_BACKOFF;
        }
        if verdict == Verdict::GiveUp {
            let text = format!(
                "gave up after {} without progress; the next retry would pass the {} retry limit: {reason}",
                window::secs(window.spent((shared.clock)())),
                window::secs(shared.settings.retry_for)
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
            source,
        });
        if token.wait(wait) {
            return if unknown {
                ItemOutcome::Unknown(CANCELED_EARLIER_UNCONFIRMED.into())
            } else {
                ItemOutcome::Canceled
            };
        }
        wait = wait.saturating_mul(2).min(MAX_BACKOFF);
        (shared.on_event)(SendEvent::RetryStarted { index });
    }
}

enum Step {
    /// The final outcome, with the stamp of the file sent when it landed.
    Final(ItemOutcome, Option<Stamp>),
    Retry {
        reason: String,
        after_digest: bool,
        /// The source file, not the connection, failed.
        source: bool,
    },
}

/// The outbox entry of `item`, for the stamp of the file at its path; a file
/// that cannot be read is a [`Step`].
fn pend(shared: &Shared, item: &Item) -> Result<Pending, Step> {
    let stamp = match source::stamp(&item.path, item.file) {
        Ok(s) => s,
        Err(e) if source::is_replaced(&e) || source::is_denied_or_missing(&e) => {
            return Err(Step::Final(ItemOutcome::Failed(format!("open: {e}")), None));
        }
        Err(e) => {
            return Err(Step::Retry {
                reason: format!("open: {e}"),
                after_digest: false,
                source: true,
            });
        }
    };
    shared
        .outbox
        .id_for(&item.path, &stamp)
        .map_err(|e| Step::Final(ItemOutcome::Failed(format!("outbox: {e}")), None))
}

/// Finishes `item`, landed as `name` under `id`, and returns `outcome`. With
/// [`SenderSettings::remove_landed`] it marks the id landed in the outbox,
/// removes the source through [`source::remove_sent`] and then forgets the
/// id; a failed removal keeps the mark. `sent` is the stamp of the file sent;
/// `None` for an id the outbox already marked landed, whose file at the path
/// matched the recorded stamp.
fn settle_landed(
    shared: &Shared,
    item: &Item,
    id: MessageId,
    name: &str,
    outcome: ItemOutcome,
    sent: Option<Stamp>,
) -> ItemOutcome {
    if !shared.settings.remove_landed {
        shared.outbox.finish(&item.path);
        return outcome;
    }
    let stamp = match sent.map_or_else(|| source::stamp(&item.path, item.file), Ok) {
        Ok(s) => s,
        Err(e) => {
            warn!(
                "{}: landed but not removed: {e}",
                crate::escape::path(&item.path)
            );
            return outcome;
        }
    };
    if let Err(e) = shared.outbox.mark_landed(&item.path, id, &stamp, name) {
        warn!("{}: outbox: {e}", crate::escape::path(&item.path));
    }
    match source::remove_sent(&item.path, &stamp) {
        Ok(()) => shared.outbox.finish(&item.path),
        Err(e) => warn!(
            "{}: landed but not removed: {e}",
            crate::escape::path(&item.path)
        ),
    }
    outcome
}

fn attempt(
    shared: &Shared,
    index: usize,
    link: &mut Option<Link>,
    id: MessageId,
    workers: &Workers,
    token: &CancelToken,
    seen: &Cell<Seen>,
) -> Step {
    let Some(item) = shared.items.get(index) else {
        return Step::Final(ItemOutcome::Failed("no such item".into()), None);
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
                    source: false,
                };
            }
            Err(LinkError { text, .. }) if token.is_canceled() => {
                debug!("{text}");
                return Step::Final(ItemOutcome::Canceled, None);
            }
            Err(LinkError { text, .. }) => return Step::Final(ItemOutcome::Failed(text), None),
        }
    }
    let Some(l) = link.as_mut() else {
        return Step::Final(ItemOutcome::Failed("no connection".into()), None);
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
    let why = Why { peer, end: l.end() };
    match result {
        Attempt::Done(Outcome::Landed { name, earlier, .. }) => Step::Final(
            ItemOutcome::Landed {
                name: escape(&name),
                earlier,
            },
            l.sent(),
        ),
        Attempt::Done(Outcome::Failed(Failure::Refused(code))) => {
            Step::Final(ItemOutcome::Failed(why.refused(code)), None)
        }
        Attempt::Done(Outcome::Failed(Failure::Protocol(r))) => {
            Step::Final(ItemOutcome::Failed(why.protocol(r)), None)
        }
        Attempt::Done(Outcome::Retry(code)) => Step::Retry {
            reason: why.retry(code),
            after_digest: false,
            source: false,
        },
        Attempt::Done(Outcome::Unknown(code)) => Step::Retry {
            reason: why.unknown(code),
            after_digest: true,
            source: false,
        },
        Attempt::Canceled => Step::Final(ItemOutcome::Canceled, None),
        Attempt::CanceledUnknown => {
            *link = None;
            Step::Final(ItemOutcome::Unknown(CANCELED_UNCONFIRMED.into()), None)
        }
        Attempt::SourceChanged(text) => Step::Retry {
            reason: text,
            after_digest: false,
            source: true,
        },
        Attempt::Conflict(text) => Step::Final(ItemOutcome::Failed(why.text(&text)), None),
        Attempt::Unusable(text) => Step::Final(ItemOutcome::Failed(text), None),
    }
}

/// The offered name for `path`: its final component.
pub fn offered_name(path: &Path) -> Option<String> {
    path.file_name()?.to_str().map(str::to_string)
}
