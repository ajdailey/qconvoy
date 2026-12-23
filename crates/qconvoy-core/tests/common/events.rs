//! Send events collected from a sender run, and the checks resume tests make
//! on them.

use std::sync::{Arc, Mutex};

use qconvoy_core::sender::SendEvent;
use qconvoy_proto::reason::Reason;

/// Collects send events.
#[derive(Default, Clone)]
pub struct Events(pub Arc<Mutex<Vec<SendEvent>>>);

impl Events {
    pub fn resumed(&self) -> Vec<u64> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                SendEvent::Progress { resumed, .. } if *resumed > 0 => Some(*resumed),
                _ => None,
            })
            .collect()
    }

    /// The reason of each retry after the receiver refused a landing:
    /// `HASH_MISMATCH`, `STAGING_FAILED` or `LANDING_FAILED`.
    pub fn landing_refusals(&self) -> Vec<String> {
        let names = [
            Reason::HashMismatch,
            Reason::StagingFailed,
            Reason::LandingFailed,
        ]
        .map(|r| format!("({})", r.name()));
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                SendEvent::Retrying { reason, .. } if names.iter().any(|n| reason.contains(n)) => {
                    Some(reason.clone())
                }
                _ => None,
            })
            .collect()
    }

    /// The number of retries that sent the file from its first byte.
    pub fn restarts_from_zero(&self) -> usize {
        let mut retried = false;
        let mut restarts = 0;
        let mut counted = false;
        for e in self.0.lock().unwrap().iter() {
            match e {
                SendEvent::RetryStarted { .. } => (retried, counted) = (true, false),
                SendEvent::Progress { resumed: 0, .. } if retried && !counted => {
                    restarts += 1;
                    counted = true;
                }
                _ => {}
            }
        }
        restarts
    }

    /// Panics when a retry followed a refused landing or sent the file from
    /// its first byte: either one lands the file while hiding the fault.
    pub fn assert_resumed_cleanly(&self) {
        let refused = self.landing_refusals();
        assert!(refused.is_empty(), "landing refused: {refused:?}");
        let restarts = self.restarts_from_zero();
        assert_eq!(restarts, 0, "{restarts} retries restarted from chunk 0");
    }
}
