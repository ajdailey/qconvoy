//! The `qconvoy-send` controller.
//!
//! [`SendController`] owns the Send table, the fields, the key and the
//! running batch, and lives on the UI thread. Input arrives as method calls
//! from the view; worker results arrive as [`SendMsg`] through
//! [`SendController::handle`]. After every change it renders the affected
//! state and the enabled state of every control.

use std::marker::PhantomData;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use qconvoy_core::cancel::CancelToken;
use qconvoy_core::sender::{Item, ItemOutcome};
use qconvoy_proto::key::Psk;

use crate::base::{Base, BaseEvent, CloseReport, KeyInfo, ProfileAsk, Startup};
use crate::catalog;
use crate::connection::Connection;
use crate::dispatch::Dispatcher;
use crate::enablement::{Enabled, Shown};
use crate::fields::SendFields;
use crate::keymap::{CommandId, KeyForm, Program};
use crate::palette;
use crate::prefs::{Channel, WindowSize};
use crate::tasks::{Run, Tasks};
use crate::view::{Answer, Ask, AskId, Request, Secret, SendView};
use crate::watchdog::{Breadcrumb, Probe};

mod actions;
mod batch;
pub mod change;
mod enable;
pub mod engine;
pub mod export;
mod moves;
mod pace;
mod rows;
pub mod table;

use batch::Batch;
pub use enable::SendControl;
use engine::{Progress, SendEngine};
use table::{RowId, RowState, Source, Table};

/// The largest Text tab text queued, in bytes.
pub const MAX_TEXT: usize = 1024 * 1024;
/// The most rows the table holds; an add past it stops with an error.
pub const MAX_ROWS: usize = 100_000;
/// The most rows one UI task inserts; an add of more continues in later
/// tasks.
pub const ADD_CHUNK: usize = 2_000;
/// The rows an add's first UI task inserts; later tasks are sized to
/// [`ADD_TASK`].
pub const ADD_FIRST: usize = 5;
/// The time an add's UI task aims for, without waits for a CPU.
pub const ADD_TASK: Duration = Duration::from_millis(5);

/// A row as the view shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowView {
    /// Offered name.
    pub name: String,
    /// Size in bytes.
    pub size: u64,
    /// Status column text.
    pub status: String,
    /// Bytes done and the size while Sending.
    pub progress: Option<(u64, u64)>,
}

/// Rows to add, at a drop position or the end.
#[derive(Debug)]
pub struct Add {
    /// Operation generation; `None` for an add Cancel does not stop.
    pub seq: Option<u64>,
    /// Drop position.
    pub at: Option<usize>,
    /// File, size and source of each row; last first while `done` is above
    /// 0.
    pub rows: Vec<(Item, u64, Source)>,
    /// One line per path that could not be added.
    pub errors: Vec<String>,
    /// Rows of this add already in the table; 0 from a worker.
    pub done: usize,
}

/// Worker results for the Send controller.
#[derive(Debug)]
pub enum SendMsg {
    /// The busy count changed.
    Busy,
    /// A shared worker result.
    Base(BaseEvent<SendFields>),
    /// Files to add, at a drop position or the end.
    Added(Add),
    /// The key file was read.
    KeyRead {
        /// Key generation.
        seq: u64,
        /// The key, or why not.
        result: Result<KeyInfo, String>,
    },
    /// Key text for Show Key.
    KeyText(Result<Secret, String>),
    /// An entered key was written to a key file.
    KeyWritten {
        /// Key generation.
        seq: u64,
        /// The file and the key, or why not.
        result: Result<(PathBuf, KeyInfo), String>,
    },
    /// Test Connection ended.
    Tested {
        /// Operation generation.
        seq: u64,
        /// The peer address, or why not.
        result: Result<String, String>,
    },
    /// A session took a row.
    Claimed {
        /// Batch generation.
        seq: u64,
        /// The row.
        id: RowId,
    },
    /// A row's delivery progressed.
    Progress {
        /// Batch generation.
        seq: u64,
        /// The row.
        id: RowId,
        /// Its progress.
        progress: Progress,
    },
    /// A row has its outcome.
    Finished {
        /// Batch generation.
        seq: u64,
        /// The row.
        id: RowId,
        /// Its outcome.
        outcome: ItemOutcome,
    },
    /// A session of the batch ended.
    SessionEnded {
        /// Batch generation.
        seq: u64,
    },
    /// Export CLI Configuration wrote this file, or why not.
    CliExported(Result<PathBuf, String>),
}

/// A dialog in flight.
#[derive(Debug)]
enum Pending {
    Profile(ProfileAsk),
    AddFiles,
    AddFolder,
    KeyFile,
    EnterKey,
    SaveKey(Psk),
    KeyForProfile,
    ExportCli,
}

/// The Send controller. Not `Send`: it stays on the UI thread.
pub struct SendController<V: SendView> {
    view: V,
    base: Base<SendMsg, SendFields, Pending>,
    engine: Arc<dyn SendEngine>,
    table: Table,
    batch: Option<Batch>,
    batch_gen: u64,
    /// The indicator state between batches: Pending while a test runs,
    /// Failed after a batch or test that failed to connect, else Idle.
    last_link: Connection,
    /// The cancelable operation in flight (an add or a test) and its
    /// generation; Cancel bumps the generation so its result is dropped.
    op: Option<Run>,
    op_gen: u64,
    /// The chunk size of the add in progress.
    add_pace: pace::Pace,
    /// Rows deleted while in transfer, with their text file, until their
    /// delivery ends.
    orphans: Vec<(RowId, Option<PathBuf>)>,
    /// Rows removed from the table, freed at the end of the next refresh.
    gone: change::Rows<table::Row>,
    text_len: usize,
    shown_controls: Shown<(SendControl, Enabled)>,
    shown_commands: Shown<(CommandId, Enabled, Option<bool>)>,
    _ui: PhantomData<Rc<()>>,
}

impl<V: SendView> SendController<V> {
    /// A controller over `view`, rendering everything, posting worker
    /// results to `post`.
    pub fn new(
        view: V,
        startup: Startup<SendFields>,
        post: Arc<dyn Dispatcher<SendMsg>>,
        engine: Arc<dyn SendEngine>,
    ) -> SendController<V> {
        let tasks = Tasks::new(post, || SendMsg::Busy);
        let mut c = SendController {
            view,
            base: Base::new(Program::Send, startup, tasks, SendMsg::Base),
            engine,
            table: Table::default(),
            batch: None,
            batch_gen: 0,
            last_link: Connection::Idle,
            op: None,
            op_gen: 0,
            add_pace: pace::Pace::default(),
            orphans: Vec::new(),
            gone: change::Rows::new(),
            text_len: 0,
            shown_controls: Shown::default(),
            shown_commands: Shown::default(),
            _ui: PhantomData,
        };
        c.base.render(&mut c.view);
        c.view.set_fields(&c.base.fields);
        c.render_selection();
        c.remove_stale_text();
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

    /// Applies a worker result.
    pub fn handle(&mut self, msg: SendMsg) {
        match msg {
            SendMsg::Busy => {}
            SendMsg::Base(e) => self.base.event(&mut self.view, e),
            SendMsg::Added(add) => self.added(add),
            SendMsg::KeyRead { seq, result } if seq == self.base.key_gen => self.key_read(result),
            SendMsg::KeyWritten { seq, result } if seq == self.base.key_gen => match result {
                Ok((path, key)) => {
                    self.base.fields.key_file = Some(path);
                    self.view.set_fields(&self.base.fields);
                    self.key_read(Ok(key));
                }
                Err(e) => self.base.key_failed(&mut self.view, e),
            },
            SendMsg::KeyRead { .. } | SendMsg::KeyWritten { .. } => {}
            SendMsg::KeyText(Ok(text)) => self.view.request(Request::ShowKeyText(text)),
            SendMsg::KeyText(Err(e)) => self.base.key_failed(&mut self.view, e),
            SendMsg::Tested { seq, result } if seq == self.op_gen => {
                self.op = None;
                let text = match result {
                    Ok(peer) => {
                        self.last_link = Connection::Idle;
                        catalog::connected(&peer)
                    }
                    Err(e) => {
                        self.last_link = Connection::Failed;
                        catalog::connect_failed(&e)
                    }
                };
                self.base.set_status(&mut self.view, text);
            }
            SendMsg::Tested { .. } => {}
            SendMsg::Claimed { seq, id } if self.is_batch(seq) => {
                if let Some(b) = &mut self.batch {
                    b.waiting = None;
                }
                self.set_state(id, RowState::Connecting, None);
                // The claimed row joins the sending count.
                self.batch_status();
            }
            SendMsg::Progress { seq, id, progress } if self.is_batch(seq) => {
                self.progress(id, progress)
            }
            SendMsg::Finished { seq, id, outcome } if self.is_batch(seq) => {
                self.finished(id, outcome)
            }
            SendMsg::SessionEnded { seq } if self.is_batch(seq) => self.session_ended(),
            SendMsg::Claimed { .. }
            | SendMsg::Progress { .. }
            | SendMsg::Finished { .. }
            | SendMsg::SessionEnded { .. } => {}
            SendMsg::CliExported(r) => self.cli_exported(r),
        }
        self.refresh();
        crate::parts::mark("refresh");
    }

    /// The indicator state: a running batch is Idle once canceled, Failed
    /// while a delivery that lost its connection waits to retry (not one
    /// whose source read failed), Up while
    /// the last delivery progress left a session established and Pending
    /// otherwise; with no batch, Pending during a test, Failed
    /// after a connection failure and Idle after any other end.
    pub fn connection(&self) -> Connection {
        match &self.batch {
            Some(b) if b.canceled => Connection::Idle,
            Some(b) if b.waiting.as_ref().is_some_and(|w| !w.source) => Connection::Failed,
            Some(b) if b.connected => Connection::Up,
            Some(_) => Connection::Pending,
            None => self.last_link,
        }
    }

    fn is_batch(&self, seq: u64) -> bool {
        self.batch.as_ref().is_some_and(|b| b.seq == seq)
    }

    /// Applies the answer to the dialog `id`; an older dialog's answer is
    /// dropped.
    pub fn answer(&mut self, id: AskId, answer: Answer) {
        if let Some((pending, answer)) = self.base.take_answer(&mut self.view, id, answer) {
            self.answered(pending, answer);
        }
        self.refresh();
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
        let switch = self.control_state(SendControl::ProfileSwitcher);
        let facts = self.facts();
        palette::entries(
            Program::Send,
            form,
            |id| self.command_with(id, &facts),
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

    /// Selects the rows at `indices`.
    pub fn select(&mut self, indices: &[usize]) {
        self.table.select(indices);
        self.render_details();
        self.refresh();
    }

    /// The Text tab now holds `bytes` bytes.
    pub fn set_text_length(&mut self, bytes: usize) {
        self.text_len = bytes;
        self.refresh();
    }

    /// The receiver host field changed.
    pub fn set_host(&mut self, text: &str) {
        self.base.fields.host = text.trim().to_string();
        self.refresh();
    }

    /// The port field changed; text that is not a port clears the port.
    pub fn set_port(&mut self, text: &str) {
        self.base.fields.port = text.trim().parse::<u16>().ok().filter(|p| *p != 0);
        self.refresh();
    }

    /// The sessions field changed.
    pub fn set_sessions(&mut self, sessions: u8) {
        self.base.fields.sessions = sessions.clamp(1, crate::fields::MAX_SESSIONS);
        self.view.set_fields(&self.base.fields);
        self.refresh();
    }

    /// The key file changed (a drop on the key field); the field shows it
    /// and the file is read on a worker.
    pub fn set_key_file(&mut self, path: Option<PathBuf>) {
        self.base.fields.key_file = path;
        self.view.set_fields(&self.base.fields);
        self.read_key();
        self.refresh();
    }

    /// Switches to the profile at `index`: its fields, then its key.
    pub fn switch_profile(&mut self, index: usize) {
        if self.batch.is_none() && self.base.switch(&mut self.view, index).is_some() {
            self.view.set_fields(&self.base.fields);
            if self.base.fields.key_file.is_some() {
                self.read_key();
            } else {
                // A profile without a key file asks for the key at use.
                self.base
                    .ask(&mut self.view, Ask::KeyText, Pending::KeyForProfile);
            }
        }
        self.refresh();
    }

    /// Runs a Manage Profiles button on the profile at `index`; a disabled
    /// one does nothing.
    pub fn manage_profile(&mut self, index: usize, command: crate::keymap::CommandId) {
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
        command: crate::keymap::CommandId,
        index: Option<usize>,
    ) -> crate::enablement::Enabled {
        self.base.manage_state(command, index)
    }

    /// Stops every worker within `bound`, then writes the settings files.
    /// Call once the window is hidden; the controller is gone afterwards.
    pub fn close(mut self, bound: Duration) -> CloseReport {
        if let Some(b) = &self.batch {
            b.cancel();
        }
        if let Some(op) = &self.op {
            op.cancel();
        }
        let joined = self.base.close(bound);
        let texts: Vec<PathBuf> = self
            .table
            .rows()
            .iter()
            .filter_map(|r| match &r.source {
                Source::Text(p) => Some(p.clone()),
                Source::File => None,
            })
            .chain(self.orphans.iter().filter_map(|(_, p)| p.clone()))
            .collect();
        actions::remove_texts(&texts);
        joined
    }
}

#[cfg(test)]
mod command_tests;
#[cfg(test)]
mod connection_tests;
#[cfg(test)]
mod help_tests;
#[cfg(test)]
mod profile_tests;
#[cfg(test)]
mod tests;
