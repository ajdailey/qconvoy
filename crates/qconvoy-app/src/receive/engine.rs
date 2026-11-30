//! The transport seam of the Receive controller: [`CoreReceive`] over
//! `qconvoy_core::receiver`, and a scripted engine in the tests.

use std::net::SocketAddr;
use std::sync::Arc;

use qconvoy_core::receiver::{Received, Receiver, ReceiverSettings};
use qconvoy_core::workers::Workers;
use qconvoy_proto::key::Psk;

/// Called on the landing thread for each file landed.
pub type OnReceived = Arc<dyn Fn(Received) + Send + Sync>;

/// Called on a session thread each time [`Started::transfers`] changes.
pub type OnTransfers = Arc<dyn Fn() + Send + Sync>;

/// A started receiver.
pub struct Started {
    /// The bound address.
    pub address: SocketAddr,
    /// Sessions receiving a file now; cheap, callable on the UI thread.
    pub transfers: Arc<dyn Fn() -> usize + Send + Sync>,
}

/// Starts receivers. `start` blocks and runs on a worker.
pub trait ReceiveEngine: Send + Sync + 'static {
    /// Binds and starts a receiver whose threads run on `workers`; closing
    /// `workers` stops it.
    fn start(
        &self,
        settings: &ReceiverSettings,
        psk: Psk,
        workers: &Workers,
        on_received: OnReceived,
        on_transfers: OnTransfers,
    ) -> Result<Started, String>;
}

/// [`ReceiveEngine`] over `qconvoy_core::receiver`.
pub struct CoreReceive;

impl ReceiveEngine for CoreReceive {
    fn start(
        &self,
        settings: &ReceiverSettings,
        psk: Psk,
        workers: &Workers,
        on_received: OnReceived,
        on_transfers: OnTransfers,
    ) -> Result<Started, String> {
        let receiver = Receiver::bind(settings, psk, on_received).map_err(|e| e.to_string())?;
        receiver.watch_transfers(Arc::new(move |_| on_transfers()));
        let address = receiver.local_addr().map_err(|e| e.to_string())?;
        let transfers = receiver.transfers();
        receiver.start(workers).map_err(|e| e.to_string())?;
        Ok(Started {
            address,
            transfers: Arc::new(move || transfers.count()),
        })
    }
}
