//! The engines, clock and update client behind the screenshots. Real files
//! go through `CoreSend` to a real `CoreReceive` on loopback, one at a time
//! in table order; each file named in `stall` goes over its own session, holds
//! after its first chunks and reports a fixed byte count until canceled, so
//! both windows show the transfers in progress. The sender's port and the
//! landing times are fixed so every run draws the same pixels.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use qconvoy_app::receive::LocalTime;
use qconvoy_app::receive::engine::{CoreReceive, OnReceived, OnTransfers, ReceiveEngine, Started};
use qconvoy_app::send::engine::{CoreSend, Delivery, OnProgress, Progress, SendEngine};
use qconvoy_app::update::Fetch;
use qconvoy_core::cancel::CancelToken;
use qconvoy_core::receiver::{Received, ReceiverSettings};
use qconvoy_core::sender::{ItemOutcome, Link};
use qconvoy_core::workers::Workers;
use qconvoy_proto::key::Psk;

/// The sender port the Received log shows.
const FROM_PORT: u16 = 50214;

/// Delivers `order` one file at a time through `CoreSend`, and holds each
/// file in `stall`, reporting its byte count.
pub struct Scripted {
    order: Vec<String>,
    stall: HashMap<String, u64>,
    turn: Mutex<usize>,
    next: Condvar,
    /// Files now held.
    pub held: AtomicUsize,
}

impl Scripted {
    pub fn new(order: Vec<String>, stall: HashMap<String, u64>) -> Scripted {
        Scripted {
            order,
            stall,
            turn: Mutex::new(0),
            next: Condvar::new(),
            held: AtomicUsize::new(0),
        }
    }
}

impl SendEngine for Scripted {
    fn deliver(&self, job: &Delivery<'_>, workers: &Workers, progress: OnProgress) -> ItemOutcome {
        let token = workers.token();
        if let Some(hold) = self.stall.get(&job.item.name) {
            return self.hold(job, workers, &progress, *hold);
        }
        let me = self.order.iter().position(|n| *n == job.item.name).unwrap();
        let mut turn = self.turn.lock().unwrap();
        while *turn != me {
            if token.is_canceled() {
                return ItemOutcome::Canceled;
            }
            turn = self
                .next
                .wait_timeout(turn, Duration::from_millis(50))
                .unwrap()
                .0;
        }
        drop(turn);
        let outcome = CoreSend.deliver(job, workers, progress);
        *self.turn.lock().unwrap() += 1;
        self.next.notify_all();
        outcome
    }

    fn test(&self, peer: &str, psk: &Psk, token: &CancelToken) -> Result<String, String> {
        CoreSend.test(peer, psk, token)
    }
}

impl Scripted {
    /// Sends the file over its own session until the stream's first report,
    /// when the receiver counts it as a transfer in progress, then reports
    /// `hold` bytes once and keeps the session open until canceled. Sending
    /// `hold` bytes takes a debug build most of the scene's wait on a loaded
    /// host, and a repeated report redraws the window until the UI loop never
    /// runs dry there.
    fn hold(
        &self,
        job: &Delivery<'_>,
        workers: &Workers,
        progress: &OnProgress,
        hold: u64,
    ) -> ItemOutcome {
        let token = workers.token();
        let Ok(mut link) = Link::connect(job.peer, job.psk, token) else {
            return ItemOutcome::Failed("connect".into());
        };
        progress(Progress::Connected);
        let Ok(id) = qconvoy_core::clock::new_id() else {
            return ItemOutcome::Failed("message id".into());
        };
        let on_sent = |_sent: u64, _resumed: u64| {
            // The batch drops a byte count that follows another report
            // within its 100 ms gap.
            if token.wait(Duration::from_millis(300)) {
                return;
            }
            progress(Progress::Done(hold));
            self.held.fetch_add(1, Ordering::SeqCst);
            while !token.wait(Duration::from_secs(1)) {}
        };
        let _ = link.deliver(id, job.item, workers, token, &on_sent);
        link.close();
        ItemOutcome::Canceled
    }
}

/// `CoreReceive` reporting every sender at [`FROM_PORT`].
pub struct FixedPeer;

impl ReceiveEngine for FixedPeer {
    fn start(
        &self,
        settings: &ReceiverSettings,
        psk: Psk,
        workers: &Workers,
        on_received: OnReceived,
        on_transfers: OnTransfers,
    ) -> Result<Started, String> {
        let fixed: OnReceived = Arc::new(move |mut r: Received| {
            if let Some(peer) = r.peer.as_mut() {
                peer.set_port(FROM_PORT);
            }
            on_received(r);
        });
        CoreReceive.start(settings, psk, workers, fixed, on_transfers)
    }
}

/// Landing times 2026-12-01 09:41:12, then 4 s apart.
#[derive(Default)]
pub struct FixedClock(AtomicU64);

impl LocalTime for FixedClock {
    fn format(&self, _unix_ms: u64) -> String {
        let n = self.0.fetch_add(1, Ordering::SeqCst);
        format!("2026-12-01 09:41:{:02}", 12 + 4 * n)
    }
}

/// The update client of a host with no network: name resolution fails.
pub struct Offline;

impl Fetch for Offline {
    fn get(&self, _url: &str, _limit: u64) -> Result<Vec<u8>, String> {
        Err(qconvoy_app::catalog::update_unreachable(
            "failed to lookup address information: Temporary failure in name resolution",
        ))
    }
}
