//! Every worker the controllers start, and the busy count.
//!
//! [`Tasks::start`] is the one start path: it takes a [`Site`], raises the
//! busy count for a [`Shows::Busy`] site, runs the work on a thread of the
//! [`Workers`] owner and posts the work's message. The busy count is lowered
//! by a guard on every exit path, a panic or a refused start included, and
//! the guard then posts the program's busy message so the view re-renders.
//!
//! A [`Run`] is a child owner for work that is stopped on its own: a send
//! batch, one row's delivery, a receiver, a cancelable operation.
//! [`Tasks::close`] cancels the owner and every live run first, then waits
//! for all of them inside one bound.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

pub use qconvoy_core::cancel::CancelToken;
use qconvoy_core::workers::{BusyGuard, SpawnError, StillRunning, Workers};

use crate::dispatch::Dispatcher;

/// What the operator sees while a site's work runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shows {
    /// The busy cursor: the busy count is raised.
    Busy,
    /// The work's own progress (table rows, the receiver status).
    Progress,
    /// Started by the operator and bounded by a small input; nothing.
    Quick,
    /// Upkeep the operator did not start; nothing.
    Upkeep,
}

/// Every place a controller starts a worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Site {
    /// Add Files, Add Folder and a drop: identify files and walk folders.
    SendAddPaths,
    /// Write the Text tab to a file in the settings directory.
    SendQueueText,
    /// Read the key file named in the Send fields.
    SendReadKey,
    /// Read the key file for Show Key.
    SendShowKey,
    /// Write a pasted key to a new key file.
    SendWriteKey,
    /// Test Connection.
    SendTestConnection,
    /// One session of a send batch.
    SendSession,
    /// Remove text files whose rows left the table, and stale ones at start.
    SendRemoveText,
    /// Bind and start the receiver.
    ReceiveStart,
    /// Stop the receiver and join its threads.
    ReceiveStop,
    /// Read the key file named in the Receive fields.
    ReceiveReadKey,
    /// Generate Key.
    ReceiveGenerateKey,
    /// Export Key.
    ReceiveExportKey,
    /// Write the program settings file, coalesced.
    SavePrefs,
    /// Write the profiles file, coalesced.
    SaveProfiles,
    /// Export Profile.
    ExportProfile,
    /// Import Profile.
    ImportProfile,
    /// Export CLI Configuration.
    ExportCliConfig,
    /// Help > Check for Updates.
    UpdateCheck,
    /// The check at startup.
    UpdateCheckStartup,
    /// The event-loop watchdog.
    Watchdog,
    /// Help > Debug Log File: open the debug log file or stop writing it.
    LogFile,
    /// Help > Open Log Folder: create the log folder before it opens.
    LogFolder,
    /// Remove debug logs older than the retention at startup.
    LogPrune,
    /// Work a view hands over: on Win32, rendering the UI icons of the
    /// theme not in use; on Win32 and AppKit, freeing the Send table rows a
    /// bulk removal took out of the view's copy.
    ViewRender,
}

impl Site {
    /// Every site.
    pub const ALL: [Site; 25] = [
        Site::SendAddPaths,
        Site::SendQueueText,
        Site::SendReadKey,
        Site::SendShowKey,
        Site::SendWriteKey,
        Site::SendTestConnection,
        Site::SendSession,
        Site::SendRemoveText,
        Site::ReceiveStart,
        Site::ReceiveStop,
        Site::ReceiveReadKey,
        Site::ReceiveGenerateKey,
        Site::ReceiveExportKey,
        Site::SavePrefs,
        Site::SaveProfiles,
        Site::ExportProfile,
        Site::ImportProfile,
        Site::ExportCliConfig,
        Site::UpdateCheck,
        Site::UpdateCheckStartup,
        Site::Watchdog,
        Site::LogFile,
        Site::LogFolder,
        Site::LogPrune,
        Site::ViewRender,
    ];

    /// What the operator sees while the site's work runs.
    pub fn shows(self) -> Shows {
        match self {
            Site::SendSession => Shows::Progress,
            Site::SendRemoveText
            | Site::SavePrefs
            | Site::SaveProfiles
            | Site::UpdateCheckStartup
            | Site::Watchdog
            | Site::LogFile
            | Site::LogFolder
            | Site::LogPrune
            | Site::ViewRender => Shows::Upkeep,
            Site::SendAddPaths
            | Site::SendQueueText
            | Site::SendReadKey
            | Site::SendShowKey
            | Site::SendWriteKey
            | Site::SendTestConnection
            | Site::ReceiveStart
            | Site::ReceiveStop
            | Site::ReceiveReadKey
            | Site::ReceiveGenerateKey
            | Site::ReceiveExportKey
            | Site::ExportProfile
            | Site::ImportProfile
            | Site::ExportCliConfig
            | Site::UpdateCheck => Shows::Busy,
        }
    }

    /// The thread name, at most 15 bytes.
    pub fn thread_name(self) -> &'static str {
        match self {
            Site::SendAddPaths => "add-paths",
            Site::SendQueueText => "queue-text",
            Site::SendReadKey | Site::ReceiveReadKey => "read-key",
            Site::SendShowKey => "show-key",
            Site::SendWriteKey => "write-key",
            Site::SendTestConnection => "test-conn",
            Site::SendSession => "send-session",
            Site::SendRemoveText => "remove-text",
            Site::ReceiveStart => "recv-start",
            Site::ReceiveStop => "recv-stop",
            Site::ReceiveGenerateKey => "generate-key",
            Site::ReceiveExportKey => "export-key",
            Site::SavePrefs => "save-prefs",
            Site::SaveProfiles => "save-profiles",
            Site::ExportProfile => "export-profile",
            Site::ImportProfile => "import-profile",
            Site::ExportCliConfig => "export-cli",
            Site::UpdateCheck => "update-check",
            Site::UpdateCheckStartup => "update-startup",
            Site::Watchdog => "watchdog",
            Site::LogFile => "log-file",
            Site::LogFolder => "log-folder",
            Site::LogPrune => "log-prune",
            Site::ViewRender => "view-render",
        }
    }
}

struct RunSet {
    closed: bool,
    live: Vec<Arc<Workers>>,
}

/// Creates [`Run`]s that [`Tasks::close`] stops. Clones share the set and
/// may be used on any thread.
#[derive(Clone)]
pub struct Runs(Arc<Mutex<RunSet>>);

impl Runs {
    fn lock(&self) -> MutexGuard<'_, RunSet> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A new child owner, refused once [`Tasks::close`] has started.
    pub fn run(&self) -> Result<Run, SpawnError> {
        let workers = Arc::new(Workers::new());
        let mut set = self.lock();
        if set.closed {
            return Err(SpawnError::Closed);
        }
        // A run nobody holds and with no thread left is finished.
        set.live
            .retain(|w| Arc::strong_count(w) > 1 || !w.running().is_empty());
        set.live.push(Arc::clone(&workers));
        Ok(Run { workers })
    }
}

/// A child [`Workers`] owner stopped on its own or by [`Tasks::close`].
pub struct Run {
    workers: Arc<Workers>,
}

impl Run {
    /// The owner the run's threads start on.
    pub fn workers(&self) -> &Workers {
        &self.workers
    }

    /// The run's cancel token.
    pub fn token(&self) -> &CancelToken {
        self.workers.token()
    }

    /// Cancels the run's work without waiting.
    pub fn cancel(&self) {
        self.workers.token().cancel();
    }

    /// Cancels the run and waits up to `bound` for its threads.
    pub fn close(&self, bound: Duration) -> Result<(), StillRunning> {
        self.workers.close(bound)
    }
}

/// Lowers the busy count, then posts the busy message.
struct BusyNote<M: Send + 'static> {
    guard: Option<BusyGuard>,
    post: Arc<dyn Dispatcher<M>>,
    busy_msg: fn() -> M,
}

impl<M: Send + 'static> Drop for BusyNote<M> {
    fn drop(&mut self) {
        drop(self.guard.take());
        self.post.post((self.busy_msg)());
    }
}

/// The worker owner of one program window.
pub struct Tasks<M: Send + 'static> {
    workers: Workers,
    runs: Runs,
    post: Arc<dyn Dispatcher<M>>,
    busy_msg: fn() -> M,
}

impl<M: Send + 'static> Tasks<M> {
    /// An open owner posting to `post`; `busy_msg` is posted after each busy
    /// count change a worker makes.
    pub fn new(post: Arc<dyn Dispatcher<M>>, busy_msg: fn() -> M) -> Tasks<M> {
        Tasks {
            workers: Workers::new(),
            runs: Runs(Arc::new(Mutex::new(RunSet {
                closed: false,
                live: Vec::new(),
            }))),
            post,
            busy_msg,
        }
    }

    /// The dispatcher the workers post to.
    pub fn poster(&self) -> Arc<dyn Dispatcher<M>> {
        Arc::clone(&self.post)
    }

    /// The run factory, for work that creates runs on a worker.
    pub fn runs(&self) -> Runs {
        self.runs.clone()
    }

    /// A new child owner; see [`Runs::run`].
    pub fn run(&self) -> Result<Run, SpawnError> {
        self.runs.run()
    }

    /// Starts `work` for `site` and posts the message it returns. The work
    /// receives `token` when given (a run's token, canceled by Cancel), else
    /// the owner's token; both are canceled by [`Self::close`]. A refused
    /// start returns the error with the busy count already lowered.
    pub fn start<F>(
        &self,
        site: Site,
        token: Option<CancelToken>,
        work: F,
    ) -> Result<(), SpawnError>
    where
        F: FnOnce(&CancelToken) -> Option<M> + Send + 'static,
    {
        let busy = (site.shows() == Shows::Busy).then(|| BusyNote {
            guard: Some(self.workers.busy()),
            post: Arc::clone(&self.post),
            busy_msg: self.busy_msg,
        });
        let post = Arc::clone(&self.post);
        self.workers.spawn(site.thread_name(), move |owner| {
            // Dropped last: the result is posted before the busy message.
            let _busy = busy;
            let token = token.unwrap_or(owner);
            if let Some(msg) = work(&token) {
                post.post(msg);
            }
        })
    }

    /// The busy count.
    pub fn busy_count(&self) -> usize {
        self.workers.busy_count()
    }

    /// Names of threads that ended in a panic, drained.
    pub fn take_panicked(&self) -> Vec<String> {
        self.workers.take_panicked()
    }

    /// Refuses new work and runs, cancels the owner and every run, then
    /// waits up to `bound` for all of their threads. Idempotent.
    pub fn close(&self, bound: Duration) -> Result<(), StillRunning> {
        let deadline = Instant::now().checked_add(bound);
        let runs = {
            let mut set = self.runs.lock();
            set.closed = true;
            set.live.clone()
        };
        self.workers.token().cancel();
        runs.iter().for_each(|w| w.token().cancel());
        let left = || deadline.map_or(bound, |d| d.saturating_duration_since(Instant::now()));
        let mut stuck = Vec::new();
        if let Err(StillRunning(names)) = self.workers.close(left()) {
            stuck.extend(names);
        }
        for w in &runs {
            if let Err(StillRunning(names)) = w.close(left()) {
                stuck.extend(names);
            }
        }
        if stuck.is_empty() {
            Ok(())
        } else {
            Err(StillRunning(stuck))
        }
    }
}

#[cfg(test)]
mod tests;
