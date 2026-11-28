//! `receive`: binds the receiver and runs it until a stop request.

use std::io::{self, Write};
use std::sync::Arc;

use log::info;
use qconvoy_core::escape::escape;
use qconvoy_core::receiver::{Received, Receiver, ReceiverSettings};
use qconvoy_proto::key::Psk;

use crate::run::Run;

/// Binds and starts the receiver on `run`'s workers and prints the bound
/// address, then one line per landed file.
pub fn start(settings: &ReceiverSettings, psk: Psk, run: &Run) -> Result<(), String> {
    let on_received = Arc::new(|r: Received| {
        let name = escape(r.entry.landed_name.as_bytes());
        info!("received {} ({} bytes) as {name}", r.entry.id, r.entry.size);
        let _ = writeln!(
            io::stdout().lock(),
            "received {name} ({} bytes)",
            r.entry.size
        );
    });
    let receiver = Receiver::bind(settings, psk, on_received).map_err(|e| e.to_string())?;
    let addr = receiver.local_addr().map_err(|e| e.to_string())?;
    receiver.start(run.workers()).map_err(|e| e.to_string())?;
    info!("receiving on {addr}");
    let mut out = io::stdout().lock();
    let _ = writeln!(
        out,
        "receiving on {addr}, landing in {}",
        settings.landing_dir.display()
    );
    let _ = out.flush();
    Ok(())
}
