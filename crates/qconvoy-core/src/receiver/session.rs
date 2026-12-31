//! One receiver connection: drives a [`ReceiverSession`] from accept to close
//! and carries out its actions against the registry, the staging files and
//! the landing thread.

use std::borrow::Cow;
use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Instant;

use log::{debug, error, warn};
use qconvoy_proto::deadline::DeadlineKind;
use qconvoy_proto::id::MessageId;
use qconvoy_proto::preamble::{Preamble, SUPPORTED};
use qconvoy_proto::reason::Reason;
use qconvoy_proto::receiver::{
    Action, LandingFailure, OfferRecords, ReceiverOutput, ReceiverSession, ReceiverState, Transfer,
};

use super::Ctx;
use super::describe::describe_reason;
use super::handshakes::{Ticket, failure, preamble_cause};
use super::registry::{Held, SessionNo};
use super::space::Reservation;
use crate::cancel::CancelToken;
use crate::landing::LandJob;
use crate::staging::{CATCH_UP_SLICE, Staging, prefix_intact};
use crate::wire::{Conn, Input};
use crate::workers::Workers;

type Outcome = Result<String, LandingFailure>;

struct Active {
    id: MessageId,
    size: u64,
    base_name: String,
    slot: Held,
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
    /// Space of the accepted offer, from its lookup until `Begin`.
    space: Option<Reservation>,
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
    failed: Option<String>,
}

/// An admitted connection.
pub(super) struct Opened {
    pub peer: SocketAddr,
    pub no: SessionNo,
    /// The sender preamble from the first flight.
    pub preamble: Preamble,
    /// When the connection was accepted; the handshake deadline runs from it.
    pub accepted: Instant,
}

/// Serves one admitted connection until its session ends. Staging sync
/// threads start on `workers`.
pub(super) fn run(
    conn: Conn,
    opened: Opened,
    ctx: &Ctx,
    workers: &Workers,
    token: &CancelToken,
    ticket: Ticket,
) {
    let Opened {
        peer,
        no,
        preamble,
        accepted,
    } = opened;
    let mut d = Driver {
        ctx,
        workers,
        no,
        peer,
        session: ReceiverSession::new(ctx.psk.clone(), SUPPORTED, ctx.config),
        conn,
        jobs: ctx.job_sender(),
        accepted,
        last_input: Instant::now(),
        active: None,
        space: None,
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
    let out = d.session.on_preamble(&preamble);
    d.note_failure(&out, &preamble_cause(&out));
    d.apply(out);
    d.serve(token);
    if let Some(cause) = d.failed.take().filter(|_| !d.stopping) {
        ctx.handshake_failed(peer, &cause);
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
                self.note_failure(&out, &describe_reason(Reason::Timeout));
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
                    (out, Cow::Owned(cause))
                }
                Ok(Some(Err(Input::Refusal(r)))) => (
                    self.session.on_refusal(r),
                    Cow::Borrowed("refusal from the sender"),
                ),
                Ok(Some(Err(Input::Message(m)))) => {
                    (self.session.on_message(m), Cow::Borrowed("handshake error"))
                }
                Err(e) => {
                    debug!("{}: connection lost: {e}", self.peer);
                    (
                        self.session.connection_lost(),
                        Cow::Borrowed("connection closed"),
                    )
                }
            };
            self.note_failure(&out, &cause);
            self.last_input = Instant::now();
            self.apply(out);
        }
    }

    /// Records why the handshake failed when `out` ends it before
    /// authentication.
    fn note_failure(&mut self, out: &[ReceiverOutput], cause: &str) {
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
                            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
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
                self.discard(id);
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

    fn look_up(&mut self, id: MessageId, size: u64) -> OfferRecords {
        let ctx = self.ctx;
        let (found, space) = super::claim::offer_records(
            &ctx.records,
            &ctx.registry,
            self.no,
            id,
            size,
            &ctx.space,
            &|r| self.session.offer_remaining(r),
            &|| self.landed_full(),
        );
        self.space = space;
        found
    }

    /// Discards the staged data of `id` unless another session or a landing
    /// holds it, and removes the slot.
    fn discard(&self, id: MessageId) -> bool {
        let records = &self.ctx.records;
        self.ctx
            .registry
            .discard(id, self.no, || records.discard(id))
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
        let space = self.space.take();
        // Dropped before the claim: its hold can be on the same slot.
        self.active = None;
        // The lookup claimed the id; a resume record discarded since then
        // took the slot with it, and this claim replaces it.
        let Some(slot) = self.ctx.registry.claim(t.id, self.no) else {
            return self.fail_staging(t.id, &std::io::Error::other("id is landing"));
        };
        let slot = Held::new(slot, self.no);
        let begun = {
            let mut state = slot.lock();
            // A session that displaced this one since the claim owns the
            // slot; `check_displaced` ends this one.
            if state.owner == self.no && !state.landing {
                Staging::begin(&self.ctx.records, t, self.workers)
                    .map(|s| state.staging = Some(s.reserving(space)))
            } else {
                Ok(())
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
            let mut state = active.slot.lock();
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
            let mut state = active.slot.lock();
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

    /// A landing that failed before the landing thread took it. Staged data
    /// that failed its hash, or whose prefix is not intact, is discarded
    /// while this session still holds the slot; the `Discard` that follows
    /// a `HASH_MISMATCH` then finds no slot.
    fn end_landing(
        &mut self,
        slot: &Held,
        id: MessageId,
        failure: LandingFailure,
    ) -> Vec<ReceiverOutput> {
        slot.lock().landing = false;
        let discard = match failure {
            LandingFailure::HashMismatch => true,
            LandingFailure::StagingFailed => !prefix_intact(&self.ctx.records, id),
            LandingFailure::LandingFailed => false,
        };
        if discard {
            self.discard(id);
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
            .is_some_and(|a| a.slot.lock().owner != self.no);
        if displaced {
            debug!("{}: displaced by another session", self.peer);
            let out = self.session.displaced();
            self.apply(out);
        }
    }

    fn catch_up(&mut self) {
        let Some(active) = &self.active else { return };
        let result = {
            let mut state = active.slot.lock();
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
            let mut state = active.slot.lock();
            let owned = state.owner == self.no;
            if owned {
                state.staging = None;
            }
            owned
        };
        if !owned {
            return;
        }
        if self.staging_failed && !prefix_intact(&self.ctx.records, id) && self.discard(id) {
            warn!("{}: staged prefix of {id} not intact; discarded", self.peer);
        }
        self.ctx.registry.release(id, self.no);
    }

    fn drop_active(&mut self, id: MessageId) {
        if self.active.as_ref().is_some_and(|a| a.id == id) {
            if let Some(a) = &self.active {
                let mut state = a.slot.lock();
                if state.owner == self.no {
                    state.staging = None;
                }
            }
            self.active = None;
        }
    }
}
