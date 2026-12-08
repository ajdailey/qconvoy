//! One receiver connection: drives a [`ReceiverSession`] from accept to close
//! and carries out its actions against the registry, the staging files and
//! the landing thread.

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Instant;

use log::{debug, error, warn};
use qconvoy_proto::deadline::DeadlineKind;
use qconvoy_proto::id::MessageId;
use qconvoy_proto::preamble::SUPPORTED;
use qconvoy_proto::receiver::{
    Action, Elsewhere, LandedRecord, LandingFailure, OfferRecords, ReceiverOutput, ReceiverSession,
    ReceiverState, StagedRecord, Transfer,
};

use super::Ctx;
use super::handshakes::{Ticket, failure, preamble_cause};
use super::registry::{SessionNo, Slot, lock};
use crate::cancel::CancelToken;
use crate::clock::now_ms;
use crate::landing::LandJob;
use crate::staging::{CATCH_UP_SLICE, Staging, prefix_intact};
use crate::wire::{Conn, Input};
use crate::workers::Workers;

type Outcome = Result<String, LandingFailure>;

struct Active {
    id: MessageId,
    size: u64,
    base_name: String,
    slot: Slot,
}

struct Driver<'a> {
    ctx: &'a Ctx,
    workers: &'a Workers,
    no: SessionNo,
    peer: SocketAddr,
    session: ReceiverSession,
    conn: Conn,
    jobs: Option<Sender<LandJob>>,
    accepted: Instant,
    last_input: Instant,
    active: Option<Active>,
    landing: Option<Receiver<Outcome>>,
    admitted: bool,
    landed: u64,
    staging_failed: bool,
    stopping: bool,
    write_failed: bool,
    closed: bool,
    /// Held until authentication; counts the connection against the
    /// handshake limits.
    handshake: Option<Ticket>,
    /// Why the handshake failed, once it has.
    failed: Option<&'static str>,
}

/// Serves one accepted connection until its session ends. Staging sync
/// threads start on `workers`.
pub(super) fn run(
    conn: Conn,
    peer: SocketAddr,
    ctx: &Ctx,
    workers: &Workers,
    no: SessionNo,
    token: &CancelToken,
    ticket: Ticket,
) {
    let now = Instant::now();
    let mut d = Driver {
        ctx,
        workers,
        no,
        peer,
        session: ReceiverSession::new(ctx.psk.clone(), SUPPORTED, ctx.config),
        conn,
        jobs: ctx.job_sender(),
        accepted: now,
        last_input: now,
        active: None,
        landing: None,
        admitted: false,
        landed: 0,
        staging_failed: false,
        stopping: false,
        write_failed: false,
        closed: false,
        handshake: Some(ticket),
        failed: None,
    };
    d.serve(token);
    if let Some(cause) = d.failed.filter(|_| !d.stopping) {
        ctx.handshake_failed(peer, cause);
    }
    if d.admitted {
        let before = ctx.sessions.fetch_sub(1, Ordering::SeqCst);
        ctx.transfers_changed(before.saturating_sub(1));
    }
    debug!("{peer}: session {no} ended");
    d.conn.finish();
}

impl Driver<'_> {
    fn serve(&mut self, token: &CancelToken) {
        while !self.closed {
            if token.is_canceled() && !self.stopping && self.landing.is_none() {
                self.stopping = true;
                if self.admitted {
                    let mid = self.active.as_ref().map(|a| a.id);
                    super::stoplog::ended(self.peer, self.no, self.landed, mid);
                }
                let out = self.session.shutting_down();
                self.apply(out);
                continue;
            }
            self.poll_landing();
            self.check_displaced();
            self.catch_up();
            if self.closed {
                break;
            }
            if self.deadline_passed() {
                let out = self.session.deadline_expired();
                self.note_failure(&out, "TIMEOUT");
                self.apply(out);
                continue;
            }
            let polled = if self.session.state() == ReceiverState::Preamble {
                self.conn.poll_preamble().map(|p| p.map(Ok))
            } else if self.landing.is_some() {
                // `poll_landing` spent the tick waiting on the landing reply.
                self.conn.poll_now().map(|i| i.map(Err))
            } else {
                self.conn.poll_input().map(|i| i.map(Err))
            };
            let (out, cause) = match polled {
                Ok(None) => continue,
                Ok(Some(Ok(preamble))) => {
                    let out = self.session.on_preamble(&preamble);
                    let cause = preamble_cause(&out);
                    (out, cause)
                }
                Ok(Some(Err(Input::Refusal(r)))) => {
                    (self.session.on_refusal(r), "refusal from the sender")
                }
                Ok(Some(Err(Input::Message(m)))) => (self.session.on_message(m), "handshake error"),
                Err(e) => {
                    debug!("{}: connection lost: {e}", self.peer);
                    (self.session.connection_lost(), "connection closed")
                }
            };
            self.note_failure(&out, cause);
            self.last_input = Instant::now();
            self.apply(out);
        }
    }

    /// Records why the handshake failed when `out` ends it before
    /// authentication.
    fn note_failure(&mut self, out: &[ReceiverOutput], cause: &'static str) {
        if self.handshake.is_some() && self.failed.is_none() {
            self.failed = failure(out, cause);
        }
    }

    fn deadline_passed(&self) -> bool {
        self.session.deadline().is_some_and(|d| {
            let since = if d.kind == DeadlineKind::Handshake {
                self.accepted
            } else {
                self.last_input
            };
            since.elapsed() >= d.after
        })
    }

    fn apply(&mut self, out: Vec<ReceiverOutput>) {
        let mut queue: VecDeque<ReceiverOutput> = out.into();
        while let Some(o) = queue.pop_front() {
            let more = match o {
                ReceiverOutput::Wire(bytes) => {
                    if !self.write_failed
                        && let Err(e) = self.conn.write(&bytes)
                    {
                        debug!("{}: write failed: {e}", self.peer);
                        self.write_failed = true;
                    }
                    Vec::new()
                }
                ReceiverOutput::Authenticated => {
                    self.handshake = None;
                    let max = self.ctx.max_sessions;
                    let admitted =
                        self.ctx
                            .sessions
                            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
                                (n < max).then(|| n.saturating_add(1))
                            });
                    self.admitted = admitted.is_ok();
                    if let Ok(before) = admitted {
                        self.ctx.transfers_changed(before.saturating_add(1));
                    }
                    self.session.admit(self.admitted)
                }
                ReceiverOutput::Act(action) => self.act(action),
            };
            queue.extend(more);
            if queue.is_empty() && self.write_failed && !self.closed {
                queue.extend(self.session.connection_lost());
            }
        }
        self.last_input = Instant::now();
    }

    fn act(&mut self, action: Action) -> Vec<ReceiverOutput> {
        match action {
            Action::Send(_) => Vec::new(),
            Action::LookUp { id, size } => {
                let records = self.look_up(id, size);
                self.session.resolve_offer(&records)
            }
            Action::Discard(id) => {
                // The staging file closes before its removal; Windows does not
                // delete an open file.
                self.drop_active(id);
                self.ctx.registry.release(id, self.no);
                self.ctx.records.discard(id);
                Vec::new()
            }
            Action::Displace(id) => {
                self.ctx.registry.displace(id, self.no);
                Vec::new()
            }
            Action::Begin(t) => self.begin(&t),
            Action::Stage { id, index, data } => self.stage(id, index, &data),
            Action::Land { id, hash } => self.land(id, hash),
            Action::Release(id) => {
                self.release(id);
                Vec::new()
            }
            Action::Close => {
                self.closed = true;
                Vec::new()
            }
        }
    }

    fn look_up(&self, id: MessageId, size: u64) -> OfferRecords {
        let records = &self.ctx.records;
        let landed = match records.landed_with_hash(id) {
            Ok(entry) => entry.map(|(e, hash)| LandedRecord {
                size: e.size,
                landed_name: e.landed_name,
                hash,
            }),
            Err(c) => {
                // A size that cannot match answers ID_CONFLICT, so an id whose
                // landed record is unreadable never lands a second time.
                error!("corrupt landed record {}", c.0.display());
                Some(LandedRecord {
                    size: size.wrapping_add(1),
                    landed_name: String::new(),
                    hash: [0; 32],
                })
            }
        };
        let staged = records
            .resume(id)
            .filter(|_| prefix_intact(records, id))
            .map(|r| StagedRecord {
                size: r.size,
                confirmed_chunks: r.confirmed,
            });
        let landed_full = landed.is_none() && self.landed_full();
        // A landing record without a landed record: a placement not yet
        // recorded, answered IN_PROGRESS until the landing thread records it.
        let elsewhere = match self.ctx.registry.elsewhere(id, self.no) {
            Elsewhere::None if landed.is_none() && records.has_intent(id) => Elsewhere::Landing,
            other => other,
        };
        OfferRecords {
            now_unix_ms: now_ms(),
            landed,
            staged,
            elsewhere,
            free_bytes: free_bytes(records.staging_dir()),
            landed_full,
        }
    }

    /// True at the landed-record cap; logs one WARN per run of refusals.
    fn landed_full(&self) -> bool {
        let ctx = self.ctx;
        let full = ctx.records.landed_count() >= ctx.max_landed;
        if !full {
            ctx.landed_full_warned.store(false, Ordering::SeqCst);
        } else if !ctx.landed_full_warned.swap(true, Ordering::SeqCst) {
            warn!(
                "{} landed records kept, the most this receiver keeps: new ids are refused \
                 LANDED_RECORDS_FULL until pruning removes expired records",
                ctx.max_landed
            );
        }
        full
    }

    fn begin(&mut self, t: &Transfer) -> Vec<ReceiverOutput> {
        self.staging_failed = false;
        let slot = self.ctx.registry.claim(t.id, self.no);
        let begun = {
            let mut state = lock(&slot);
            if state.landing {
                Err(std::io::Error::other("id is landing"))
            } else {
                Staging::begin(&self.ctx.records, t, self.workers).map(|s| state.staging = Some(s))
            }
        };
        self.active = Some(Active {
            id: t.id,
            size: t.size,
            base_name: t.landed_name.clone(),
            slot,
        });
        match begun {
            Ok(()) => {
                crate::oplog::start(self.peer, "receiving", t.id, &t.offered_name, t.size);
                crate::oplog::resume(self.peer, t.id, t.first_chunk, t.size);
                Vec::new()
            }
            Err(e) => self.fail_staging(t.id, &e),
        }
    }

    fn fail_staging(&mut self, id: MessageId, e: &std::io::Error) -> Vec<ReceiverOutput> {
        error!("{}: staging {id} failed: {e}", self.peer);
        self.staging_failed = true;
        self.session.staging_failed()
    }

    fn stage(&mut self, id: MessageId, index: u64, data: &[u8]) -> Vec<ReceiverOutput> {
        let Some(active) = &self.active else {
            return Vec::new();
        };
        let result = {
            let mut state = lock(&active.slot);
            if state.owner != self.no {
                None
            } else {
                state.staging.as_mut().map(|s| s.stage(index, data))
            }
        };
        match result {
            None => self.session.displaced(),
            Some(Ok(())) => Vec::new(),
            Some(Err(e)) => self.fail_staging(id, &e),
        }
    }

    fn land(&mut self, id: MessageId, hash: [u8; 32]) -> Vec<ReceiverOutput> {
        let Some(active) = self.active.take() else {
            return self
                .session
                .landing_finished(Err(LandingFailure::StagingFailed));
        };
        let staging = {
            let mut state = lock(&active.slot);
            if state.owner != self.no {
                None
            } else {
                state.landing = true;
                state.staging.take()
            }
        };
        let Some(mut staging) = staging else {
            return self
                .session
                .landing_finished(Err(LandingFailure::StagingFailed));
        };
        let verified = staging
            .catch_up(u64::MAX)
            .map(|_| staging.hash() == Some(hash));
        let staged = match verified {
            Ok(false) => Err(LandingFailure::HashMismatch),
            Ok(true) => staging.sync_all().map_err(|e| {
                error!("{}: final sync of {id} failed: {e}", self.peer);
                LandingFailure::StagingFailed
            }),
            Err(e) => {
                error!("{}: reading back {id} failed: {e}", self.peer);
                Err(LandingFailure::StagingFailed)
            }
        };
        drop(staging);
        let job_sender = self.jobs.clone();
        let job = staged.and_then(|s| {
            job_sender
                .map(|tx| (tx, s))
                .ok_or(LandingFailure::LandingFailed)
        });
        match job {
            Ok((tx, staged)) => {
                let (reply, rx) = mpsc::channel();
                let sent = tx.send(LandJob {
                    id,
                    size: active.size,
                    base_name: active.base_name,
                    hash,
                    staged,
                    peer: self.peer,
                    reply,
                });
                if sent.is_ok() {
                    self.landing = Some(rx);
                    return Vec::new();
                }
                self.end_landing(&active.slot, id, LandingFailure::LandingFailed)
            }
            Err(failure) => self.end_landing(&active.slot, id, failure),
        }
    }

    /// A landing that failed before the landing thread took it.
    fn end_landing(
        &mut self,
        slot: &Slot,
        id: MessageId,
        failure: LandingFailure,
    ) -> Vec<ReceiverOutput> {
        lock(slot).landing = false;
        if failure == LandingFailure::StagingFailed && !prefix_intact(&self.ctx.records, id) {
            self.ctx.records.discard(id);
        }
        self.ctx.registry.release(id, self.no);
        self.session.landing_finished(Err(failure))
    }

    /// Waits up to one tick for the landing thread's reply and applies it, so
    /// `ACK` or `NAK` goes out as soon as the landing ends.
    fn poll_landing(&mut self) {
        let Some(rx) = &self.landing else { return };
        let outcome = match rx.recv_timeout(crate::wire::TICK) {
            Ok(outcome) => outcome,
            Err(RecvTimeoutError::Timeout) => return,
            Err(RecvTimeoutError::Disconnected) => Err(LandingFailure::LandingFailed),
        };
        self.landing = None;
        if outcome.is_ok() {
            self.landed = self.landed.saturating_add(1);
        }
        let out = self.session.landing_finished(outcome);
        self.apply(out);
    }

    fn check_displaced(&mut self) {
        let displaced = self
            .active
            .as_ref()
            .is_some_and(|a| lock(&a.slot).owner != self.no);
        if displaced {
            debug!("{}: displaced by another session", self.peer);
            let out = self.session.displaced();
            self.apply(out);
        }
    }

    fn catch_up(&mut self) {
        let Some(active) = &self.active else { return };
        let result = {
            let mut state = lock(&active.slot);
            let owned = state.owner == self.no;
            match state.staging.as_mut() {
                Some(s) if owned => s.check_sync().and_then(|()| s.catch_up(CATCH_UP_SLICE)),
                _ => Ok(true),
            }
        };
        if let Err(e) = result {
            let id = active.id;
            let out = self.fail_staging(id, &e);
            self.apply(out);
        }
    }

    fn release(&mut self, id: MessageId) {
        let Some(active) = self.active.take() else {
            return;
        };
        if active.id != id {
            self.active = Some(active);
            return;
        }
        let owned = {
            let mut state = lock(&active.slot);
            let owned = state.owner == self.no;
            if owned {
                state.staging = None;
            }
            owned
        };
        if !owned {
            return;
        }
        if self.staging_failed && !prefix_intact(&self.ctx.records, id) {
            warn!("{}: staged prefix of {id} not intact; discarded", self.peer);
            self.ctx.records.discard(id);
        }
        self.ctx.registry.release(id, self.no);
    }

    fn drop_active(&mut self, id: MessageId) {
        if self.active.as_ref().is_some_and(|a| a.id == id) {
            if let Some(a) = &self.active {
                let mut state = lock(&a.slot);
                if state.owner == self.no {
                    state.staging = None;
                }
            }
            self.active = None;
        }
    }
}

/// Bytes available to this process on the staging file system. A failed
/// query is logged and allows any size, so the transfer fails as
/// `STAGING_FAILED` only if the disk is full.
fn free_bytes(staging: &std::path::Path) -> u64 {
    fs4::available_space(staging).unwrap_or_else(|e| {
        warn!("free space of {}: {e}", staging.display());
        u64::MAX
    })
}
