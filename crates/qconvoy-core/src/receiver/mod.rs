//! The receiver: accept loop, admission, connection, handshake and session
//! limits, the landing thread and one thread per admitted connection, all
//! owned by a [`Workers`].

use std::fs;
use std::io;
use std::net::{SocketAddr, TcpListener};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Instant;

use log::{info, warn};
use qconvoy_proto::key::Psk;
use qconvoy_proto::limits::{DEFAULT_RESUME_RETENTION_SECS, DEFAULT_SESSIONS, ID_WINDOW_PAST_MS};
use qconvoy_proto::receiver::ReceiverConfig;

use crate::allow::AllowList;
use crate::clock::now_ms;
use crate::landing::{LandJob, Lander, Placement, probe};
use crate::records::{LandedEntry, Records};
use crate::workers::Workers;

mod accept;
mod admission;
mod claim;
mod describe;
mod handshakes;
mod lookup;
pub(crate) mod registry;
mod session;
pub(crate) mod space;
mod stoplog;

#[cfg(test)]
mod transfer_space_tests;

pub use admission::{MAX_PENDING, MAX_REPLAY};
pub use handshakes::{FAILURE_WARNS, MAX_HANDSHAKES, MAX_HANDSHAKES_PER_SOURCE};
use handshakes::{WarnRate, shown};
use registry::Registry;
use space::Space;

/// Landed records kept before a new id is refused `LANDED_RECORDS_FULL`.
pub const MAX_LANDED_RECORDS: usize = 1_000_000;

/// Receiver settings.
#[derive(Debug, Clone)]
pub struct ReceiverSettings {
    /// Address to bind.
    pub address: SocketAddr,
    /// Directory files land in.
    pub landing_dir: PathBuf,
    /// Directory for staging files and records; on the landing directory's file system.
    pub staging_dir: PathBuf,
    /// Maximum file size in bytes, 0 for no limit.
    pub max_file_size: u64,
    /// Session limit.
    pub sessions: usize,
    /// Resume retention advertised in `WELCOME`, in seconds.
    pub resume_retention_secs: u32,
    /// Landed records kept; past it an id not landed is refused
    /// `LANDED_RECORDS_FULL` until pruning removes records.
    pub max_landed_records: usize,
    /// Addresses and prefixes a connection must come from; empty for any.
    pub allow: AllowList,
}

impl ReceiverSettings {
    /// Settings with the protocol defaults and a staging directory beside `landing_dir`.
    pub fn new(address: SocketAddr, landing_dir: PathBuf) -> ReceiverSettings {
        let staging_dir = default_staging_dir(&landing_dir);
        ReceiverSettings {
            address,
            landing_dir,
            staging_dir,
            max_file_size: 0,
            sessions: DEFAULT_SESSIONS,
            resume_retention_secs: DEFAULT_RESUME_RETENTION_SECS,
            max_landed_records: MAX_LANDED_RECORDS,
            allow: AllowList::default(),
        }
    }
}

/// `<landing>.staging` beside the landing directory.
pub fn default_staging_dir(landing: &std::path::Path) -> PathBuf {
    qconvoy_sys::service::beside(landing)
}

/// One received file, reported as it lands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Received {
    /// The landed record.
    pub entry: LandedEntry,
    /// Full path of the landed file.
    pub path: PathBuf,
    /// The sender's address; `None` for a landing finished at start from
    /// its landing record.
    pub peer: Option<SocketAddr>,
}

/// Shared state of a running receiver.
pub(crate) struct Ctx {
    pub psk: Psk,
    pub config: ReceiverConfig,
    pub records: Records,
    pub registry: Arc<Registry>,
    pub space: Space,
    pub max_sessions: usize,
    pub max_landed: usize,
    /// Checked at accept, before admission.
    pub allow: AllowList,
    /// Set by the first refusal at the landed-record cap, cleared by the next
    /// offer under it, so one WARN covers a burst of refusals.
    pub landed_full_warned: AtomicBool,
    /// Rate of the WARN lines for failed handshakes.
    pub failures: Mutex<WarnRate>,
    pub sessions: AtomicUsize,
    pub next_session: AtomicU64,
    pub jobs: Mutex<Option<Sender<LandJob>>>,
    pub on_transfers: OnceLock<OnTransfers>,
}

impl Ctx {
    /// Logs a failed handshake with `peer` and its `cause`, within
    /// [`FAILURE_WARNS`] lines a minute.
    pub fn handshake_failed(&self, peer: SocketAddr, cause: &str) {
        let logged = self
            .failures
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .admit(Instant::now());
        if logged {
            warn!("{}: handshake failed: {cause}", shown(peer));
        }
    }

    /// Logs a connection closed at accept before admission, within the rate
    /// [`Self::handshake_failed`] keeps.
    pub fn not_admitted(&self, peer: SocketAddr, cause: &str) {
        let logged = self
            .failures
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .admit(Instant::now());
        if logged {
            warn!("{}: not admitted: {cause}", shown(peer));
        }
    }

    /// Reports `count` authenticated sessions to the watcher, if one is set.
    pub fn transfers_changed(&self, count: usize) {
        if let Some(f) = self.on_transfers.get() {
            f(count);
        }
    }

    pub fn job_sender(&self) -> Option<Sender<LandJob>> {
        self.jobs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// A bound receiver, not yet accepting.
pub struct Receiver {
    socket: TcpListener,
    lock: fs::File,
    ctx: Arc<Ctx>,
    lander: Lander,
    resume_retention_ms: u64,
}

/// Called with the new count each time a session authenticates or an
/// authenticated session ends, on that session's thread.
pub type OnTransfers = Arc<dyn Fn(usize) + Send + Sync>;

/// The number of authenticated sessions of one receiver, in any state.
#[derive(Clone)]
pub struct Transfers(Arc<Ctx>);

impl Transfers {
    /// Authenticated sessions now.
    pub fn count(&self) -> usize {
        self.0.sessions.load(Ordering::SeqCst)
    }
}

/// Receiver setup failures.
#[derive(Debug)]
pub struct SetupError(pub String);

impl std::fmt::Display for SetupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SetupError {}

fn setup<T>(what: &str, r: io::Result<T>) -> Result<T, SetupError> {
    r.map_err(|e| SetupError(format!("{what}: {e}")))
}

impl Receiver {
    /// Creates the directories, finishes interrupted landings, prunes expired
    /// records and binds the socket. `on_received` is called on the landing
    /// thread for each file landed.
    pub fn bind(
        settings: &ReceiverSettings,
        psk: Psk,
        on_received: Arc<dyn Fn(Received) + Send + Sync>,
    ) -> Result<Receiver, SetupError> {
        let landing = &settings.landing_dir;
        let staging = &settings.staging_dir;
        setup("landing directory", fs::create_dir_all(landing))?;
        setup(
            "staging directory",
            crate::durable::create_private_dir(staging),
        )?;
        setup(
            "record directories",
            crate::durable::create_private_dir(&staging.join("records")),
        )?;
        // Before the records, so a second receiver fails without reading the
        // logs another is appending to.
        let lock = lock_staging(staging)?;
        let records = setup(
            "record directories",
            Records::open(staging, settings.max_landed_records),
        )?;
        let placement = setup("placement probe", probe(staging, landing, &records.dirs()))?;
        info!(
            "placement into {}: {}",
            crate::escape::path(landing),
            match placement {
                Placement::Rename => "no-replace rename",
                Placement::Link => "hard link (no-replace rename unsupported)",
            }
        );
        let registry = Arc::new(Registry::default());
        let landing_dir = landing.clone();
        let lander = Lander {
            landing_dir: landing.clone(),
            records: records.clone(),
            registry: Arc::clone(&registry),
            placement,
            on_landed: Arc::new(move |entry: &LandedEntry, peer: Option<SocketAddr>| {
                on_received(Received {
                    entry: entry.clone(),
                    path: landing_dir.join(&entry.landed_name),
                    peer,
                });
            }),
            stuck: Mutex::default(),
        };
        lander.recover();
        let resume_retention_ms = u64::from(settings.resume_retention_secs) * 1000;
        records.prune(
            now_ms(),
            ID_WINDOW_PAST_MS,
            resume_retention_ms,
            &|_| false,
            &|| false,
        );
        let socket = setup(
            &format!("bind {}", settings.address),
            TcpListener::bind(settings.address),
        )?;
        setup("listening socket", socket.set_nonblocking(true))?;
        if !settings.allow.is_empty() {
            info!("connections allowed from {} only", settings.allow);
        }
        let ctx = Arc::new(Ctx {
            psk,
            config: ReceiverConfig {
                max_file_size: settings.max_file_size,
                resume_retention_secs: settings.resume_retention_secs,
            },
            records,
            registry,
            space: Space::of(staging.clone()),
            max_sessions: settings.sessions.max(1),
            max_landed: settings.max_landed_records,
            allow: settings.allow.clone(),
            landed_full_warned: AtomicBool::new(false),
            failures: Mutex::new(WarnRate::new(FAILURE_WARNS)),
            sessions: AtomicUsize::new(0),
            next_session: AtomicU64::new(1),
            jobs: Mutex::new(None),
            on_transfers: OnceLock::new(),
        });
        Ok(Receiver {
            socket,
            lock,
            ctx,
            lander,
            resume_retention_ms,
        })
    }

    /// A handle reading how many sessions are authenticated, valid after
    /// [`Self::start`].
    pub fn transfers(&self) -> Transfers {
        Transfers(Arc::clone(&self.ctx))
    }

    /// Calls `f` with the count [`Transfers::count`] reads each time it
    /// changes. Set it before [`Self::start`]; a second call is ignored.
    pub fn watch_transfers(&self, f: OnTransfers) {
        let _ = self.ctx.on_transfers.set(f);
    }

    /// The bound address.
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.socket.local_addr()
    }

    /// Starts the landing thread and the accept loop on `workers`. Both end
    /// after `workers` is canceled: the accept loop at once, closing the
    /// socket; the landing thread once every session has ended and every
    /// queued landing is recorded.
    pub fn start(self, workers: &Workers) -> Result<(), SetupError> {
        let (tx, rx) = mpsc::channel();
        *self.ctx.jobs.lock().unwrap_or_else(PoisonError::into_inner) = Some(tx);
        let lander = self.lander;
        let lock = self.lock;
        setup(
            "landing thread",
            workers
                .spawn("landing", move |_| {
                    lander.run(rx);
                    // The landing thread ends last; the staging directory is free after it.
                    drop(lock);
                })
                .map_err(io::Error::other),
        )?;
        let w = workers.clone();
        let Receiver {
            socket,
            ctx,
            resume_retention_ms,
            ..
        } = self;
        setup(
            "accept thread",
            workers
                .spawn("accept", move |token| {
                    accept::run(&socket, &ctx, &w, &token, resume_retention_ms);
                    // Dropping the last job sender lets the landing thread end
                    // after the sessions holding a clone.
                    ctx.jobs
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .take();
                })
                .map_err(io::Error::other),
        )
    }
}

/// Takes the exclusive lock on `<staging>/records/lock`, held until the
/// landing thread ends. A second receiver on the same staging directory fails
/// to start.
fn lock_staging(staging: &std::path::Path) -> Result<fs::File, SetupError> {
    let path = staging.join("records").join("lock");
    let file = setup("staging lock", crate::durable::open_or_create(&path))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(fs::TryLockError::WouldBlock) => Err(SetupError(format!(
            "staging directory {} is in use by another receiver",
            staging.display()
        ))),
        Err(fs::TryLockError::Error(e)) => Err(SetupError(format!("staging lock: {e}"))),
    }
}
