//! The landing thread: places verified, synced staging files into the landing
//! directory under a free name and records each id as landed.
//!
//! Placement is create-only. [`Placement::Link`] hard-links the staging file
//! under the landed name, which fails when the name exists, then removes the
//! staging name. [`Placement::Rename`] serves file systems without hard links:
//! it renames after checking that the name is free, so a file another process
//! creates under that name in between is replaced.
//!
//! Before placement the lander compares the staging path with the identity
//! and length taken when the hash verified, and fails the landing on a
//! difference, so a staging file replaced or resized in between never lands.

use std::io;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};

use log::{error, info, warn};
use qconvoy_proto::id::MessageId;
use qconvoy_proto::names::candidate;
use qconvoy_proto::receiver::LandingFailure;

use crate::clock::now_ms;
use crate::durable::{self, remove, sync_parent};
use crate::escape::escape;
use crate::platform::platform;
use crate::receiver::registry::Registry;
use crate::records::{IntentEntry, LandedEntry, Records};
use crate::staging::StagedFile;

/// Collision suffixes tried before a landing fails.
const MAX_CANDIDATES: u64 = 10_000;

/// How a staged file is placed under its landed name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// Hard link, then remove the staging name.
    Link,
    /// Rename after an existence check.
    Rename,
}

/// A file verified against its `DIGEST` hash and synced.
pub struct LandJob {
    /// Message id.
    pub id: MessageId,
    /// File size.
    pub size: u64,
    /// Landed name before collision handling.
    pub base_name: String,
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
    pub landing_dir: PathBuf,
    /// The record store.
    pub records: Records,
    /// The id registry.
    pub registry: Arc<Registry>,
    /// The placement mode found by [`probe`].
    pub placement: Placement,
    /// Called with each landed record.
    pub on_landed: OnLanded,
}

impl Lander {
    /// Runs jobs until every sender of `jobs` is dropped. Jobs queued when
    /// the receiver stops are still landed.
    pub fn run(&self, jobs: Receiver<LandJob>) {
        for job in jobs {
            let outcome = self.land(
                job.id,
                job.size,
                &job.base_name,
                Some(job.staged),
                Some(job.peer),
            );
            if outcome.is_err() {
                // Staged data stays for a resume.
                self.registry.finish_landing(job.id);
            }
            let _ = job.reply.send(outcome);
        }
    }

    /// Places the staging file of `id`, which must still match `staged`
    /// when given; recovery after a restart has no identity to compare.
    fn land(
        &self,
        id: MessageId,
        size: u64,
        base: &str,
        staged: Option<StagedFile>,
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
                    return Err(LandingFailure::LandingFailed);
                }
                continue;
            }
            let intent = IntentEntry {
                id,
                size,
                landed_name: name.clone(),
            };
            if let Err(e) = self.records.put_intent(&intent) {
                error!("landing {id}: cannot write the landing record: {e}");
                return Err(LandingFailure::LandingFailed);
            }
            if let Some(expect) = staged
                && !unchanged(id, &staging, expect)
            {
                let _ = self.records.remove_intent(id);
                return Err(LandingFailure::LandingFailed);
            }
            match self.place(&staging, &target) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    n = n.saturating_add(1);
                    continue;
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

    /// The create-only placement. Once the file is under `target`, a failure
    /// to remove or sync the staging name is logged, not returned, so the
    /// landing is completed and never repeated under another name.
    fn place(&self, staging: &Path, target: &Path) -> io::Result<()> {
        match self.placement {
            Placement::Link => crate::durable::hard_link(staging, target)?,
            Placement::Rename => {
                if target.symlink_metadata().is_ok() {
                    return Err(io::ErrorKind::AlreadyExists.into());
                }
                crate::durable::rename(staging, target)?;
            }
        }
        if let Err(e) = remove(staging) {
            warn!("cannot remove {}: {e}", staging.display());
        }
        Ok(())
    }

    /// Steps 4 and 5 after placement: sync the landing directory, record the
    /// id, then remove the resume and landing records.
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
            self.records.put_landed(&entry)?;
            (self.on_landed)(&entry, peer);
            Ok(())
        });
        if let Err(e) = durable {
            // The landing record stays; recovery at the next start finishes it.
            error!("landing {id}: placed but not recorded: {e}");
            return Err(LandingFailure::LandingFailed);
        }
        self.registry.finish_landing(id);
        self.records.discard(id);
        if let Err(e) = self.records.remove_intent(id) {
            warn!("landing {id}: cannot remove the landing record: {e}");
        }
        info!("landed {id} as {}", escape(intent.landed_name.as_bytes()));
        Ok(())
    }

    /// Finishes landings a crash interrupted, from their landing records.
    /// Runs before the receiver accepts connections.
    pub fn recover(&self) {
        for intent in self.records.intents() {
            let intent = match intent {
                Ok(i) => i,
                Err(c) => {
                    error!("corrupt landing record {}; left in place", c.0.display());
                    continue;
                }
            };
            self.recover_one(&intent);
        }
    }

    fn recover_one(&self, intent: &IntentEntry) {
        let id = intent.id;
        if matches!(self.records.landed(id), Ok(Some(_))) {
            self.records.discard(id);
            let _ = self.records.remove_intent(id);
            return;
        }
        let staging = self.records.staging_file(id);
        let target = self.landing_dir.join(&intent.landed_name);
        let staged = staging.metadata().ok();
        let placed = target.metadata().ok();
        let completed = match (&staged, &placed) {
            (None, Some(_)) => true,
            (Some(s), Some(t)) => platform()
                .same_file(s, t)
                .unwrap_or(s.len() == t.len() && t.len() == intent.size),
            _ => false,
        };
        if completed {
            info!(
                "recovering landed {id} as {}",
                escape(intent.landed_name.as_bytes())
            );
            let _ = self.complete(intent, None);
        } else if staged.is_some_and(|s| s.len() == intent.size) {
            info!("recovering the landing of {id}");
            let outcome = self.land(id, intent.size, &intent.landed_name, None, None);
            if outcome.is_err() {
                self.registry.finish_landing(id);
            }
        } else {
            error!("landing {id}: staging and landed file both missing; record removed");
            self.records.discard(id);
            let _ = self.records.remove_intent(id);
        }
    }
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

/// Chooses the placement mode: [`Placement::Link`] when a probe file in
/// `staging` can be hard-linked into `landing`, [`Placement::Rename`] when it
/// can only be renamed there. Fails when the two directories are on different
/// file systems, since placement would then copy the file.
pub fn probe(staging: &Path, landing: &Path) -> io::Result<Placement> {
    let key = crate::clock::random_key()?;
    let token = crate::hex::encode(key.get(..8).unwrap_or_default());
    let src = staging.join(format!(".probe-{token}"));
    let dst = landing.join(format!(".qconvoy-probe-{token}"));
    drop(durable::create_new(&src)?);
    let mode = match durable::hard_link(&src, &dst) {
        Ok(()) => Ok(Placement::Link),
        Err(_) => durable::rename(&src, &dst).map(|()| Placement::Rename),
    };
    let _ = durable::remove(&src);
    let _ = durable::remove(&dst);
    mode.map_err(|e| {
        io::Error::new(
            e.kind(),
            format!(
                "staging {} and landing {} must be on one file system: {e}",
                staging.display(),
                landing.display()
            ),
        )
    })
}

#[cfg(test)]
#[path = "landing_tests.rs"]
mod tests;
