//! The accept thread: accepts, closes a connection from outside the allow
//! list, admits through the [`Gate`], applies the connection and handshake
//! caps and starts one session thread per admitted connection.

use std::io;
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use log::{debug, error, info, warn};
use qconvoy_proto::limits::{EXTRA_CONNECTIONS, ID_WINDOW_PAST_MS};

use super::admission::{Admitted, Event, Gate, PENDING_POLL};
use super::handshakes::{
    Handshakes, Limit, MAX_HANDSHAKES, MAX_HANDSHAKES_PER_SOURCE, REFUSAL_WARNS, Ticket, WarnRate,
    shown,
};
use super::{Ctx, describe, session};
use crate::cancel::CancelToken;
use crate::clock::now_ms;
use crate::workers::{SpawnError, Workers};

/// How often the accept loop prunes expired records.
const PRUNE_INTERVAL: Duration = Duration::from_secs(3600);

pub(super) fn run(
    socket: &TcpListener,
    ctx: &Arc<Ctx>,
    workers: &Workers,
    token: &CancelToken,
    resume_retention_ms: u64,
) {
    let mut limits = Limits {
        connections: Arc::new(AtomicUsize::new(0)),
        max_connections: ctx.max_sessions.saturating_add(EXTRA_CONNECTIONS),
        handshakes: Handshakes::new(MAX_HANDSHAKES, MAX_HANDSHAKES_PER_SOURCE),
        refusals: WarnRate::new(REFUSAL_WARNS),
    };
    let mut gate = Gate::new(&ctx.psk);
    let mut events = Vec::new();
    let mut polled = Instant::now();
    let mut pruned = Instant::now();
    while !token.is_canceled() {
        report_suppressed(ctx, &mut limits.refusals);
        if pruned.elapsed() >= PRUNE_INTERVAL {
            let registry = Arc::clone(&ctx.registry);
            ctx.records.prune(
                now_ms(),
                ID_WINDOW_PAST_MS,
                resume_retention_ms,
                &|id| registry.holds(id),
                &|| token.is_canceled(),
            );
            pruned = Instant::now();
        }
        let idle = match socket.accept() {
            Ok((stream, peer)) => {
                if ctx.allow.admits(peer.ip()) {
                    gate.accept(stream, peer, Instant::now(), now_ms(), &mut events);
                } else {
                    // Closed before the pending list, the caps and any reply.
                    drop(stream);
                    ctx.not_admitted(peer, describe::NOT_ALLOWED);
                }
                false
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => true,
            Err(e) => {
                warn!("accept failed: {e}");
                true
            }
        };
        if gate.waiting() && (idle || polled.elapsed() >= PENDING_POLL) {
            gate.poll(Instant::now(), now_ms(), &mut events);
            polled = Instant::now();
        }
        for event in events.drain(..) {
            match event {
                Event::Admitted(a) => limits.start(a, ctx, workers),
                Event::Closed { peer, cause } => ctx.not_admitted(peer, &cause),
            }
        }
        if idle {
            token.wait(if gate.waiting() {
                PENDING_POLL
            } else {
                crate::wire::TICK
            });
        }
    }
    info!("receiver stopped accepting");
}

/// The accept thread's counts of admitted connections.
struct Limits {
    connections: Arc<AtomicUsize>,
    max_connections: usize,
    handshakes: Arc<Handshakes>,
    refusals: WarnRate,
}

impl Limits {
    /// Starts a session thread for `a`, or closes it at the connection or
    /// handshake limit with no reply.
    fn start(&mut self, a: Admitted, ctx: &Arc<Ctx>, workers: &Workers) {
        let ticket = if self.connections.load(Ordering::SeqCst) >= self.max_connections {
            Err(Limit::Connections(self.max_connections))
        } else {
            self.handshakes.enter(a.peer.ip())
        };
        let ticket = match ticket {
            Ok(t) => t,
            Err(limit) => {
                if self.refusals.admit(Instant::now()) {
                    warn!("{}: closed at accept: {limit}", shown(a.peer));
                }
                return;
            }
        };
        self.connections.fetch_add(1, Ordering::SeqCst);
        let guard = ConnGuard(Arc::clone(&self.connections));
        let ctx = Arc::clone(ctx);
        let no = ctx.next_session.fetch_add(1, Ordering::SeqCst);
        let peer = a.peer;
        let w = workers.clone();
        let spawned = workers.spawn(&format!("session-{no}"), move |token| {
            let _guard = guard;
            serve(a, &ctx, &w, no, &token, ticket);
        });
        match spawned {
            Ok(()) => {}
            // A connection accepted while the ordered shutdown closes Workers.
            Err(SpawnError::Closed) => debug!("{peer}: closed at shutdown"),
            Err(e) => error!("{peer}: {e}"),
        }
    }
}

/// Logs the counts of connections closed at accept and of failed handshakes
/// left without a WARN line in a rate window that has ended.
fn report_suppressed(ctx: &Ctx, refusals: &mut WarnRate) {
    let now = Instant::now();
    if let Some(n) = refusals.take_suppressed(now) {
        warn!("{n} more connections closed at accept at a limit, not logged one by one");
    }
    let failures = ctx
        .failures
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take_suppressed(now);
    if let Some(n) = failures {
        warn!("{n} more failed admissions and handshakes, not logged one by one");
    }
}

fn serve(a: Admitted, ctx: &Ctx, workers: &Workers, no: u64, token: &CancelToken, ticket: Ticket) {
    let peer = a.peer;
    let opened = session::Opened {
        peer,
        no,
        preamble: a.preamble,
        accepted: a.accepted,
    };
    match crate::wire::Conn::new(a.stream) {
        Ok(conn) => session::run(conn, opened, ctx, workers, token, ticket),
        Err(e) => warn!("{peer}: socket setup failed: {e}"),
    }
}

struct ConnGuard(Arc<AtomicUsize>);

impl Drop for ConnGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}
