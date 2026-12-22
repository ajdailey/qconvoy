//! The `qconvoy-receive` controller.
//!
//! [`ReceiveController`] owns the fields, the key, the one receiver and the
//! Received log, and lives on the UI thread. The receiver runs on its own
//! [`Run`]: Receive binds and starts it on a worker, Stop closes the run on a
//! worker inside [`STOP_BOUND`]. Switching profile stops the receiver, and
//! asks first while a transfer is in progress.

use std::marker::PhantomData;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use qconvoy_core::cancel::CancelToken;
use qconvoy_core::escape;
use qconvoy_core::receiver::Received;
use qconvoy_core::workers::StillRunning;

use crate::base::{Base, BaseEvent, CloseReport, KeyInfo, ProfileAsk, Startup};
use crate::catalog::{self, Text};
use crate::connection::Connection;
use crate::dispatch::Dispatcher;
use crate::enablement::{Enabled, Shown};
use crate::fields::ReceiveFields;
use crate::keymap::{CommandId, KeyForm, Program};
use crate::palette;
use crate::prefs::{Channel, WindowSize};
use crate::tasks::{Run, Tasks};
use crate::view::{Answer, Ask, AskId, FileKind, ReceiveView};
use crate::watchdog::{Breadcrumb, Probe};

mod actions;
mod enable;
pub mod engine;
pub mod log;

pub use enable::ReceiveControl;
use engine::{ReceiveEngine, Started};
pub use log::{MAX_LOG, ReceivedLog, ReceivedRow};

/// How long Stop waits for the receiver's threads.
pub const STOP_BOUND: Duration = Duration::from_secs(10);

/// Formats a landing time for the Received log in local time. Each frontend
/// supplies one over its toolkit's clock.
pub trait LocalTime: Send + Sync {
    /// `unix_ms` as local date and time.
    fn format(&self, unix_ms: u64) -> String;
}

/// Worker results for the Receive controller.
pub enum ReceiveMsg {
    /// The busy count changed.
    Busy,
    /// A shared worker result.
    Base(BaseEvent<ReceiveFields>),
    /// The key file was read.
    KeyRead {
        /// Key generation.
        seq: u64,
        /// The key, or why not.
        result: Result<KeyInfo, String>,
    },
    /// Generate Key wrote a new key file.
    KeyWritten {
        /// Key generation.
        seq: u64,
        /// The file and the key, or why not.
        result: Result<(PathBuf, KeyInfo), String>,
    },
    /// Export Key wrote a copy.
    KeyExported(Result<PathBuf, String>),
    /// The receiver started, or why not.
    Started {
        /// Receiver generation.
        seq: u64,
        /// The started receiver.
        result: Result<Started, String>,
    },
    /// The receiver's threads ended.
    Stopped {
        /// Receiver generation.
        seq: u64,
        /// Threads still running past [`STOP_BOUND`].
        result: Result<(), StillRunning>,
    },
    /// A file landed.
    Received(Received),
    /// The number of sessions receiving changed.
    Transfers,
}

impl std::fmt::Debug for ReceiveMsg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            ReceiveMsg::Busy => "Busy",
            ReceiveMsg::Base(_) => "Base",
            ReceiveMsg::KeyRead { .. } => "KeyRead",
            ReceiveMsg::KeyWritten { .. } => "KeyWritten",
            ReceiveMsg::KeyExported(_) => "KeyExported",
            ReceiveMsg::Started { .. } => "Started",
            ReceiveMsg::Stopped { .. } => "Stopped",
            ReceiveMsg::Received(_) => "Received",
            ReceiveMsg::Transfers => "Transfers",
        };
        f.write_str(name)
    }
}

/// The receiver's state.
enum State {
    Stopped,
    Starting {
        seq: u64,
        run: Run,
    },
    Running {
        seq: u64,
        run: Run,
        address: SocketAddr,
        transfers: Arc<dyn Fn() -> usize + Send + Sync>,
    },
    Stopping {
        seq: u64,
    },
}

/// A dialog in flight.
#[derive(Debug)]
enum Pending {
    Profile(ProfileAsk),
    Landing,
    Staging,
    KeyFile,
    GenerateKey,
    ExportKey,
    Switch(usize),
}

/// The Receive controller. Not `Send`: it stays on the UI thread.
pub struct ReceiveController<V: ReceiveView> {
    view: V,
    base: Base<ReceiveMsg, ReceiveFields, Pending>,
    engine: Arc<dyn ReceiveEngine>,
    time: Arc<dyn LocalTime>,
    state: State,
    run_gen: u64,
    /// The last start failed; cleared by the next start or a profile switch.
    failed: bool,
    /// Receive at Startup is waiting for the key.
    start_when_keyed: bool,
    log: ReceivedLog,
    shown_controls: Shown<(ReceiveControl, Enabled)>,
    shown_commands: Shown<(CommandId, Enabled, Option<bool>)>,
    /// The Allow from error last rendered; `None` before the first render.
    shown_allow: Option<Option<String>>,
    _ui: PhantomData<Rc<()>>,
}

impl<V: ReceiveView> ReceiveController<V> {
    /// A controller over `view`, rendering everything, posting worker
    /// results to `post`. With Receive at Startup on, the receiver starts
    /// once the key is read.
    pub fn new(
        view: V,
        startup: Startup<ReceiveFields>,
        post: Arc<dyn Dispatcher<ReceiveMsg>>,
        engine: Arc<dyn ReceiveEngine>,
        time: Arc<dyn LocalTime>,
    ) -> ReceiveController<V> {
        let tasks = Tasks::new(post, || ReceiveMsg::Busy);
        let mut c = ReceiveController {
            view,
            base: Base::new(Program::Receive, startup, tasks, ReceiveMsg::Base),
            engine,
            time,
            state: State::Stopped,
            run_gen: 0,
            failed: false,
            start_when_keyed: false,
            log: ReceivedLog::default(),
            shown_controls: Shown::default(),
            shown_commands: Shown::default(),
            shown_allow: None,
            _ui: PhantomData,
        };
        c.base.render(&mut c.view);
        c.view.set_fields(&c.base.fields);
        c.start_when_keyed = c.base.prefs.receive_at_startup;
        c.read_key();
        c.base.startup_upkeep(&mut c.view);
        c.refresh();
        c
    }

    /// The view.
    pub fn view(&self) -> &V {
        &self.view
    }

    /// The view, mutable.
    pub fn view_mut(&mut self) -> &mut V {
        &mut self.view
    }

    /// True while the receiver runs.
    pub fn receiving(&self) -> bool {
        matches!(self.state, State::Running { .. })
    }

    /// The address the receiver is bound to while it runs.
    pub fn address(&self) -> Option<SocketAddr> {
        match &self.state {
            State::Running { address, .. } => Some(*address),
            _ => None,
        }
    }

    /// The Received log.
    pub fn log(&self) -> &ReceivedLog {
        &self.log
    }

    /// Applies a worker result.
    pub fn handle(&mut self, msg: ReceiveMsg) {
        match msg {
            ReceiveMsg::Busy => {}
            ReceiveMsg::Base(e) => self.base.event(&mut self.view, e),
            ReceiveMsg::KeyRead { seq, result } if seq == self.base.key_gen => {
                self.key_read(result)
            }
            ReceiveMsg::KeyWritten { seq, result } if seq == self.base.key_gen => match result {
                Ok((path, key)) => {
                    let text = catalog::key_written(&escape::path(&path));
                    self.base.fields.key_file = Some(path);
                    self.view.set_fields(&self.base.fields);
                    self.key_read(Ok(key));
                    self.base.set_status(&mut self.view, text);
                }
                Err(e) => self.base.key_failed(&mut self.view, e),
            },
            ReceiveMsg::KeyRead { .. } | ReceiveMsg::KeyWritten { .. } => {}
            ReceiveMsg::KeyExported(Ok(path)) => {
                let text = catalog::key_written(&escape::path(&path));
                self.base.set_status(&mut self.view, text);
            }
            ReceiveMsg::KeyExported(Err(e)) => self.base.fail(&mut self.view, e),
            ReceiveMsg::Started { seq, result } => self.started(seq, result),
            ReceiveMsg::Stopped { seq, result } => {
                if matches!(self.state, State::Stopping { seq: g } if g == seq) {
                    self.state = State::Stopped;
                    match result {
                        // After a failed start the status keeps its reason.
                        Ok(()) if self.failed => {}
                        Ok(()) => self
                            .base
                            .set_status(&mut self.view, catalog::text(Text::Stopped).into()),
                        Err(StillRunning(names)) => {
                            self.base.fail(&mut self.view, names.join(", "))
                        }
                    }
                }
            }
            ReceiveMsg::Received(r) => self.received(r),
            ReceiveMsg::Transfers => self.render_receiving(),
        }
        self.refresh();
    }

    /// The indicator state: Up while listening, Pending while starting,
    /// Failed after a failed start, else Idle.
    pub fn connection(&self) -> Connection {
        match self.state {
            State::Starting { .. } => Connection::Pending,
            State::Running { .. } => Connection::Up,
            State::Stopped | State::Stopping { .. } if self.failed => Connection::Failed,
            State::Stopped | State::Stopping { .. } => Connection::Idle,
        }
    }

    /// Applies the answer to the dialog `id`; an older dialog's answer is
    /// dropped.
    pub fn answer(&mut self, id: AskId, answer: Answer) {
        let Some((pending, answer)) = self.base.take_answer(&mut self.view, id, answer) else {
            self.refresh();
            return;
        };
        match (pending, answer) {
            (Pending::Profile(ask), a) => self.base.profile_answer(&mut self.view, ask, a),
            (Pending::Landing, Answer::Path(p)) => self.set_landing(Some(p)),
            (Pending::Staging, Answer::Path(p)) => self.set_staging(Some(p)),
            (Pending::KeyFile, Answer::Path(p)) => self.set_key_file(Some(p)),
            (Pending::GenerateKey, Answer::Path(p)) => self.generate_key(p),
            (Pending::ExportKey, Answer::Path(p)) => self.export_key(p),
            (Pending::Switch(index), Answer::Yes) => {
                self.stop();
                self.switch(index);
            }
            _ => {}
        }
        self.refresh();
    }

    /// The listen address field changed; text that is not an IP address
    /// clears it.
    pub fn set_bind(&mut self, text: &str) {
        self.base.fields.bind = text.trim().parse().ok();
        self.refresh();
    }

    /// The port field changed.
    pub fn set_port(&mut self, text: &str) {
        self.base.fields.port = text.trim().parse::<u16>().ok().filter(|p| *p != 0);
        self.refresh();
    }

    /// The Allow from field changed; an entry that does not parse shows an
    /// error beside it and disables Receive.
    pub fn set_allow(&mut self, text: &str) {
        self.base.fields.allow = text.to_string();
        self.refresh();
    }

    /// The landing folder changed.
    pub fn set_landing(&mut self, path: Option<PathBuf>) {
        self.base.fields.landing_dir = path;
        self.view.set_fields(&self.base.fields);
        self.refresh();
    }

    /// The staging folder changed; `None` for the default beside the
    /// landing folder.
    pub fn set_staging(&mut self, path: Option<PathBuf>) {
        self.base.fields.staging_dir = path;
        self.view.set_fields(&self.base.fields);
        self.refresh();
    }

    /// The key file changed; the file is read on a worker.
    pub fn set_key_file(&mut self, path: Option<PathBuf>) {
        self.base.fields.key_file = path;
        self.view.set_fields(&self.base.fields);
        self.read_key();
        self.refresh();
    }

    /// Opens the chooser for the landing folder, the staging folder or the
    /// key file.
    pub fn browse(&mut self, field: ReceiveControl) {
        if self.control_state(field).is_err() {
            return;
        }
        let (ask, pending) = match field {
            ReceiveControl::BrowseLanding => (Ask::Open(FileKind::Directory), Pending::Landing),
            ReceiveControl::BrowseStaging => (Ask::Open(FileKind::Directory), Pending::Staging),
            ReceiveControl::BrowseKey => (Ask::Open(FileKind::Key), Pending::KeyFile),
            _ => return,
        };
        self.base.ask(&mut self.view, ask, pending);
    }

    /// Selects the Received log rows `ids`.
    pub fn select(&mut self, ids: &[u64]) {
        self.log.select(ids);
        self.refresh();
    }

    /// Switches to the profile at `index`, stopping the receiver first and
    /// asking first while a transfer is in progress.
    pub fn switch_profile(&mut self, index: usize) {
        if self.control_state(ReceiveControl::ProfileSwitcher).is_err() {
            return;
        }
        let transfers = match &self.state {
            State::Running { transfers, .. } => transfers(),
            _ => 0,
        };
        if transfers > 0 {
            let name = self
                .base
                .profiles
                .list()
                .get(index)
                .map(|p| p.name.clone())
                .unwrap_or_default();
            let ask = Ask::Confirm {
                title: catalog::text(Text::SwitchProfileTitle),
                text: catalog::confirm_switch(&name, transfers),
            };
            self.base.ask(&mut self.view, ask, Pending::Switch(index));
        } else {
            self.stop();
            self.switch(index);
        }
        self.refresh();
    }

    /// Runs a Manage Profiles button on the profile at `index`; a disabled
    /// one does nothing.
    pub fn manage_profile(&mut self, index: usize, command: CommandId) {
        if self.base.manage_state(command, Some(index)).is_ok() {
            self.base
                .profile_command(&mut self.view, command, Some(index), Pending::Profile);
        }
        self.refresh();
    }

    /// The enabled state of a Manage Profiles button on the list row
    /// `index`.
    pub fn manage_state(
        &self,
        command: CommandId,
        index: Option<usize>,
    ) -> crate::enablement::Enabled {
        self.base.manage_state(command, index)
    }

    /// The command palette's entries, keys in `form`.
    pub fn palette(&self, form: KeyForm) -> Vec<palette::Entry> {
        let names: Vec<String> = self
            .base
            .profiles
            .list()
            .iter()
            .map(|p| p.name.clone())
            .collect();
        let switch = self.control_state(ReceiveControl::ProfileSwitcher);
        palette::entries(
            Program::Receive,
            form,
            |id| self.command_state(id),
            &names,
            switch,
        )
    }

    /// Runs a palette entry; a disabled one does nothing.
    pub fn run_entry(&mut self, target: palette::Target) {
        match target {
            palette::Target::Command(id) => self.command(id),
            palette::Target::Profile(i) => self.switch_profile(i),
        }
    }

    /// The update dialog's options changed.
    pub fn set_update_options(&mut self, at_startup: bool, channel: Channel) {
        self.base
            .set_update_options(&mut self.view, at_startup, channel);
    }

    /// Starts the event-loop watchdog thread; see [`crate::watchdog`].
    pub fn start_watchdog(
        &mut self,
        probe: Arc<Probe>,
        crumbs: Arc<Breadcrumb>,
        post: Arc<dyn Fn() + Send + Sync>,
    ) {
        self.base
            .start_watchdog(&mut self.view, probe, crumbs, post);
    }

    /// Runs the view's `work` on a worker; see
    /// [`crate::base::Base::start_view_render`].
    pub fn start_view_render(&mut self, work: Box<dyn FnOnce(&CancelToken) + Send>) {
        self.base.start_view_render(&mut self.view, work);
    }

    /// The main window was resized.
    pub fn resized(&mut self, size: WindowSize) {
        self.base.resized(size);
    }

    /// Stops the receiver and every worker within `bound`, then writes the
    /// settings files. Call once the window is hidden.
    pub fn close(mut self, bound: Duration) -> CloseReport {
        if let State::Starting { run, .. } | State::Running { run, .. } = &self.state {
            run.cancel();
        }
        self.base.close(bound)
    }

    fn refresh(&mut self) {
        let c = self.connection();
        self.base.set_connection(&mut self.view, c);
        self.view.set_busy(self.base.busy());
        let controls = self.shown_controls.changes(self.controls());
        if !controls.is_empty() {
            self.view.set_controls(&controls);
        }
        let commands = self.shown_commands.changes(self.commands());
        if !commands.is_empty() {
            self.view.set_commands(&commands);
        }
        self.render_allow_error();
    }
}

#[cfg(test)]
mod allow_tests;
#[cfg(test)]
mod command_tests;
#[cfg(test)]
mod tests;
