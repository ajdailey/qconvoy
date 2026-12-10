//! The transport seam of the Send controller: [`CoreSend`] over
//! `qconvoy_core::sender`, and a scripted engine in the tests.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use qconvoy_core::cancel::CancelToken;
use qconvoy_core::sender::{self, Item, ItemOutcome, Link, SendEvent, SenderSettings};
use qconvoy_core::workers::Workers;
use qconvoy_proto::key::Psk;

/// How long one file is retried without progress before it is reported, as
/// the CLI does.
pub const RETRY_FOR: Duration = Duration::from_secs(3600);

/// One file to deliver.
pub struct Delivery<'a> {
    /// `host:port`.
    pub peer: &'a str,
    /// The key.
    pub psk: &'a Psk,
    /// The file.
    pub item: &'a Item,
    /// Pending ids by source path, kept across runs.
    pub outbox: &'a Path,
}

/// Progress of one delivery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    /// A session completed the handshake.
    Connected,
    /// Bytes the receiver holds or was sent in this attempt.
    Done(u64),
    /// The attempt ended and the file is retried after a wait.
    Retrying {
        /// Why, and the wait.
        why: String,
        /// True when the session stays established for the next attempt.
        connected: bool,
        /// True when reading the source file failed, not the connection.
        source: bool,
    },
    /// The wait after [`Progress::Retrying`] ended and the next attempt
    /// starts.
    RetryStarted,
}

/// Receives [`Progress`] on the delivery's threads.
pub type OnProgress = Arc<dyn Fn(Progress) + Send + Sync>;

/// Delivers files and tests connections. Every method blocks and runs on a
/// worker.
pub trait SendEngine: Send + Sync + 'static {
    /// Delivers one file, starting its threads on `workers`; canceling
    /// `workers` ends it with [`ItemOutcome::Canceled`] or
    /// [`ItemOutcome::Unknown`].
    fn deliver(&self, job: &Delivery<'_>, workers: &Workers, progress: OnProgress) -> ItemOutcome;
    /// Connects to `peer` and completes the handshake; the peer address on
    /// success.
    fn test(&self, peer: &str, psk: &Psk, token: &CancelToken) -> Result<String, String>;
}

/// [`SendEngine`] over `qconvoy_core::sender`.
pub struct CoreSend;

impl SendEngine for CoreSend {
    fn deliver(&self, job: &Delivery<'_>, workers: &Workers, progress: OnProgress) -> ItemOutcome {
        let settings = SenderSettings {
            peer: job.peer.to_string(),
            sessions: 1,
            retry_for: RETRY_FOR,
            outbox_dir: Some(job.outbox.to_path_buf()),
            remove_landed: false,
        };
        let on_event = Arc::new(move |e: SendEvent| match e {
            SendEvent::Connected { .. } => progress(Progress::Connected),
            SendEvent::Progress { sent, resumed, .. } => {
                progress(Progress::Done(sent.saturating_add(resumed)));
            }
            SendEvent::Retrying {
                reason,
                wait,
                connected,
                source,
                ..
            } => {
                progress(Progress::Retrying {
                    why: format!("{reason}; retry in {}s", wait.as_secs()),
                    connected,
                    source,
                });
            }
            SendEvent::RetryStarted { .. } => progress(Progress::RetryStarted),
            SendEvent::Finished { .. } => {}
        });
        match sender::send(
            settings,
            job.psk.clone(),
            vec![job.item.clone()],
            workers,
            on_event,
        ) {
            Ok(outcomes) => outcomes.into_iter().next().unwrap_or(ItemOutcome::Canceled),
            Err(e) => ItemOutcome::Failed(e.to_string()),
        }
    }

    fn test(&self, peer: &str, psk: &Psk, token: &CancelToken) -> Result<String, String> {
        let link = Link::connect(peer, psk, token).map_err(|e| e.text)?;
        let addr = link.peer().to_string();
        link.close();
        Ok(addr)
    }
}
