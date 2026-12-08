//! The landing thread: places verified, synced staging files into the landing
//! directory under a free name and records each id as landed.
//!
//! The lander writes a landing record (the intent) before placement and
//! removes it after the landed record. While an intent exists, an offer of its
//! id is answered `IN_PROGRESS`. Placement is create-only ([`Placement`]).
//!
//! Before placement the lander compares the staging path with the identity
//! and length taken when the hash verified, and fails the landing on a
//! difference, so a staging file replaced or resized in between never lands.

use std::io;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use log::{error, info, warn};
use qconvoy_proto::id::MessageId;
use qconvoy_proto::names::candidate;
use qconvoy_proto::receiver::LandingFailure;

pub use crate::placement::{Placement, probe};

use crate::clock::now_ms;
use crate::durable::sync_parent;
use crate::escape::escape;
use crate::receiver::registry::Registry;
use crate::records::{IntentEntry, LandedEntry, Records};
use crate::staging::StagedFile;

/// Collision suffixes tried before a landing fails.
const MAX_CANDIDATES: u64 = 10_000;

/// How often the landing thread retries a placed landing whose landed record
/// could not be written.
pub const RETRY_PLACED: Duration = Duration::from_secs(2);

/// A file verified against its `DIGEST` hash and synced.
pub struct LandJob {
    /// Message id.
    pub id: MessageId,
    /// File size.
    pub size: u64,
    /// Landed name before collision handling.
    pub base_name: String,
    /// The verified BLAKE3 hash.
    pub hash: [u8; 32],
    /// The staging file when its hash verified.
    pub staged: StagedFile,
    /// The sending peer.
    pub peer: SocketAddr,
    /// Receives the landed name or the failure; the session may be gone.
    pub reply: Sender<Result<String, LandingFailure>>,
}

/// Called with each landed record and its sender; `None` for a landing
/// finished by [`Lander::recover`].
pub type OnLanded = Arc<dyn Fn(&LandedEntry, Option<SocketAddr>) + Send + Sync>;

/// Placement settings and shared state for the landing thread.
pub struct Lander {
    /// The landing directory.
    pub landing_dir: std::path::PathBuf,
    /// The record store.
    pub records: Records,
    /// The id registry.
    pub registry: Arc<Registry>,
    /// The placement mode found by [`probe`].
    pub placement: Placement,
    /// Called with each landed record.
    pub on_landed: OnLanded,
    /// Landings whose intent stayed after a failure, retried every
    /// [`RETRY_PLACED`].
    pub stuck: Mutex<Vec<IntentEntry>>,
}

impl Lander {
    /// Runs jobs until every sender of `jobs` is dropped. Jobs queued when
    /// the receiver stops are still landed. Between jobs, and every
    /// [`RETRY_PLACED`], retries the landings left with an intent.
    pub fn run(&self, jobs: Receiver<LandJob>) {
        loop {
            let job = match jobs.recv_timeout(RETRY_PLACED) {
                Ok(job) => job,
                Err(RecvTimeoutError::Timeout) => {
                    self.retry_stuck();
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            };
            self.retry_stuck();
            let outcome = self.land(
                job.id,
                job.size,
                &job.base_name,
                job.hash,
                job.staged,
                Some(job.peer),
            );
            if outcome.is_err() {
                // Staged data stays for a resume.
                self.registry.finish_landing(job.id);
            }
            let _ = job.reply.send(outcome);
        }
        self.retry_stuck();
    }

    /// Places the staging file of `id`, which must still match `staged`.
    fn land(
        &self,
        id: MessageId,
        size: u64,
        base: &str,
        hash: [u8; 32],
        staged: StagedFile,
        peer: Option<SocketAddr>,
    ) -> Result<String, LandingFailure> {
        let staging = self.records.staging_file(id);
        let mut n = 0;
        loop {
            let name = candidate(base, n);
            let target = self.landing_dir.join(&name);
            if target.symlink_metadata().is_ok() {
                n = n.saturating_add(1);
                if n > MAX_CANDIDATES {
                    error!("landing {id}: no free name for {}", escape(base.as_bytes()));
                    let _ = self.records.remove_intent(id);
                    return Err(LandingFailure::LandingFailed);
                }
                continue;
            }
            let intent = IntentEntry {
                id,
                size,
                landed_name: name.clone(),
                base_name: base.to_string(),
                hash,
                staged,
            };
            if let Err(e) = self.records.put_intent(&intent) {
                error!("landing {id}: cannot write the landing record: {e}");
                let _ = self.records.remove_intent(id);
                return Err(LandingFailure::LandingFailed);
            }
            if !unchanged(id, &staging, staged) {
                let _ = self.records.remove_intent(id);
                return Err(LandingFailure::LandingFailed);
            }
            match self.placement.place(&staging, &target) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    n = n.saturating_add(1);
                    continue;
                }
                // A rename that moved the file and still reported an error.
                Err(e) if staging.symlink_metadata().is_err() => {
                    warn!("landing {id}: placement reported {e} after the move");
                }
                Err(e) => {
                    error!(
                        "landing {id}: cannot place {}: {e}",
                        escape(name.as_bytes())
                    );
                    let _ = self.records.remove_intent(id);
                    return Err(LandingFailure::LandingFailed);
                }
            }
            return self.complete(&intent, peer).map(|()| name);
        }
    }

    /// Steps 4 and 5 after placement: sync the landing directory, record the
    /// id, then remove the resume and landing records. On a failure the
    /// intent stays and the landing joins [`Self::stuck`].
    fn complete(
        &self,
        intent: &IntentEntry,
        peer: Option<SocketAddr>,
    ) -> Result<(), LandingFailure> {
        let id = intent.id;
        let durable = sync_parent(&self.landing_dir.join(&intent.landed_name)).and_then(|()| {
            let entry = LandedEntry {
                id,
                size: intent.size,
                landed_name: intent.landed_name.clone(),
                landed_ms: now_ms(),
            };
            self.records.put_landed(&entry, &intent.hash)?;
            (self.on_landed)(&entry, peer);
            Ok(())
        });
        if let Err(e) = durable {
            error!("landing {id}: placed but not recorded: {e}; retried every {RETRY_PLACED:?}");
            self.add_stuck(intent);
            return Err(LandingFailure::LandingFailed);
        }
        self.registry.finish_landing(id);
        self.records.discard_landed(id);
        if let Err(e) = self.records.remove_landed_intent(id) {
            warn!("landing {id}: cannot remove the landing record: {e}");
        }
        info!("landed {id} as {}", escape(intent.landed_name.as_bytes()));
        Ok(())
    }

    fn add_stuck(&self, intent: &IntentEntry) {
        let mut stuck = self.stuck.lock().unwrap_or_else(PoisonError::into_inner);
        if !stuck.iter().any(|i| i.id == intent.id) {
            stuck.push(intent.clone());
        }
    }

    /// Retries each landing in [`Self::stuck`]; one that leaves no intent
    /// behind is dropped from the list.
    fn retry_stuck(&self) {
        let stuck = std::mem::take(&mut *self.stuck.lock().unwrap_or_else(PoisonError::into_inner));
        for intent in stuck {
            self.recover_one(&intent);
            if self.records.has_intent(intent.id) {
                self.add_stuck(&intent);
            }
        }
    }

    /// Finishes landings a crash interrupted, from their landing records.
    /// Runs before the receiver accepts connections.
    pub fn recover(&self) {
        for intent in self.records.intents() {
            let intent = match intent {
                Ok(i) => i,
                Err(c) => {
                    error!(
                        "corrupt landing record {}; left in place, and its id is refused \
                         IN_PROGRESS until it is removed",
                        c.0.display()
                    );
                    continue;
                }
            };
            self.recover_one(&intent);
        }
    }

    /// Completes, repeats or drops one interrupted landing. A missing staging
    /// file means placement happened, whether or not the landed file is
    /// still there; so does a staging file with another hard link, which
    /// under [`Placement::Link`] is the landed file under a name a consumer
    /// gave it.
    fn recover_one(&self, intent: &IntentEntry) {
        let id = intent.id;
        if matches!(self.records.landed(id), Ok(Some(_))) {
            self.records.discard_landed(id);
            let _ = self.records.remove_landed_intent(id);
            return;
        }
        let staging = self.records.staging_file(id);
        let name = escape(intent.landed_name.as_bytes());
        match StagedFile::at(&staging) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                info!("recovering landed {id} as {name}");
                let _ = self.complete(intent, None);
            }
            Err(e) => {
                error!("landing {id}: cannot read the staging file: {e}; record kept");
                self.add_stuck(intent);
            }
            Ok(now) if now != intent.staged => {
                error!("landing {id}: staging file differs from the one verified; discarded");
                self.records.discard(id);
                let _ = self.records.remove_intent(id);
            }
            Ok(_) if self.placed_under(intent) => {
                info!("recovering landed {id} as {name}");
                let _ = self.complete(intent, None);
            }
            Ok(_) if linked_elsewhere(&staging) => {
                info!("recovering landed {id} as {name}, since moved to another name");
                let _ = self.complete(intent, None);
            }
            Ok(_) => {
                info!("recovering the landing of {id}");
                let outcome = self.land(
                    id,
                    intent.size,
                    &intent.base_name,
                    intent.hash,
                    intent.staged,
                    None,
                );
                if outcome.is_err() {
                    self.registry.finish_landing(id);
                }
            }
        }
    }

    /// True when the intent's landed name holds the verified staging file: a
    /// hard link made before the staging name was removed.
    fn placed_under(&self, intent: &IntentEntry) -> bool {
        let target = self.landing_dir.join(&intent.landed_name);
        crate::source::identify(&target).is_ok_and(|file| file == intent.staged.file)
    }
}

/// True when the staging file at `path` has more than one hard link.
fn linked_elsewhere(path: &Path) -> bool {
    crate::source::open_regular(path)
        .and_then(|file| crate::platform::platform().link_count(&file))
        .is_ok_and(|links| links > 1)
}

/// True when the staging file at `path` is still `expect`; logs the
/// difference otherwise.
fn unchanged(id: MessageId, path: &Path, expect: StagedFile) -> bool {
    match StagedFile::at(path) {
        Ok(now) if now == expect => true,
        Ok(now) => {
            error!(
                "landing {id}: staging file changed after its hash verified \
                 (identity {:?} -> {:?}, length {} -> {}); not placed",
                expect.file, now.file, expect.len, now.len
            );
            false
        }
        Err(e) => {
            error!("landing {id}: cannot check the staging file: {e}; not placed");
            false
        }
    }
}

#[cfg(test)]
#[path = "landing_tests.rs"]
mod tests;
