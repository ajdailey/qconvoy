//! Send commands and dialog answers.

use std::io::Write;
use std::ops::Range;
use std::path::{Path, PathBuf};

use log::warn;
use qconvoy_core::escape;
use qconvoy_core::sender::{self, Item};
use qconvoy_proto::key::Psk;

use super::{ADD_CHUNK, ADD_FIRST, Add, MAX_ROWS, MAX_TEXT, Pending, SendController, SendMsg};
use crate::base::{KeyInfo, read_key};
use crate::catalog::{self, Text};
use crate::connection::Connection;
use crate::keymap::CommandId;
use crate::send::batch::Batch;
use crate::send::table::{RowState, Source};
use crate::tasks::Site;
use crate::view::{Answer, Ask, FileKind, Request, Secret, SendView};

/// The folder holding Text tab files, in the settings directory.
pub(crate) const TEXT_DIR: &str = "text";

/// Removes Text tab files, logging a failure. Runs on a worker or at close.
pub(crate) fn remove_texts(paths: &[PathBuf]) {
    for p in paths {
        if let Err(e) = qconvoy_core::durable::remove(p) {
            warn!("{}: {e}", escape::path(p));
        }
    }
}

/// Writes `text` to a new owner-only file in `dir` and returns its item.
fn write_text(dir: &Path, text: &str) -> Result<(Item, u64), String> {
    let fail = |e: std::io::Error| format!("{}: {e}", escape::path(dir));
    std::fs::create_dir_all(dir).map_err(fail)?;
    let id = qconvoy_core::clock::new_id().map_err(fail)?;
    let path = dir.join(format!("{id}.txt"));
    let mut f = qconvoy_core::durable::create_private(&path).map_err(fail)?;
    f.write_all(text.as_bytes())
        .and_then(|()| f.sync_all())
        .map_err(fail)?;
    drop(f);
    let name = catalog::text_file_name(qconvoy_core::clock::now_ms());
    let item = Item::new(path, name).map_err(fail)?;
    Ok((item, u64::try_from(text.len()).unwrap_or(u64::MAX)))
}

impl<V: SendView> SendController<V> {
    /// Runs a menu, toolbar, button or palette command.
    pub fn command(&mut self, id: CommandId) {
        let state = self.command_state(id);
        if state.is_err() {
            return;
        }
        match id {
            CommandId::AddFiles => self.base.ask(
                &mut self.view,
                Ask::OpenFiles(FileKind::Send),
                Pending::AddFiles,
            ),
            CommandId::AddFolder => self.base.ask(
                &mut self.view,
                Ask::Open(FileKind::SendFolder),
                Pending::AddFolder,
            ),
            CommandId::Send => self.send(),
            CommandId::TestConnection => self.test_connection(),
            CommandId::Cancel => self.cancel(),
            CommandId::ShowKey => self.show_key(),
            CommandId::EnterKey => self
                .base
                .ask(&mut self.view, Ask::KeyText, Pending::EnterKey),
            CommandId::RemoveSelected => {
                let before = self.table.rows().len();
                let rows = self.table.rows();
                let free: Vec<usize> = self
                    .table
                    .selected()
                    .iter()
                    .copied()
                    .filter(|i| rows.get(*i).is_some_and(|r| !r.state.in_transfer()))
                    .collect();
                self.removed(&free);
                self.removal_status(before);
                crate::parts::mark("status");
            }
            CommandId::DeleteRows => {
                let before = self.table.rows().len();
                self.delete_selected();
                self.removal_status(before);
            }
            CommandId::MoveUp => self.moved(super::table::Table::move_up),
            CommandId::MoveDown => self.moved(super::table::Table::move_down),
            CommandId::MoveToTop => self.moved(super::table::Table::move_to_top),
            CommandId::MoveToBottom => self.moved(super::table::Table::move_to_bottom),
            CommandId::CopyDetails => {
                if let Some(row) = self.single() {
                    let log = crate::logs::get().map(crate::logs::Logs::lines);
                    let text = super::rows::copied_details(row, &log.unwrap_or_default());
                    self.view.request(Request::CopyText(text));
                }
            }
            CommandId::ShowInFolder => {
                if let Some(row) = self.single() {
                    let path = row.item.path.clone();
                    self.view.request(Request::ShowInFolder(path));
                }
            }
            CommandId::SaveProfile
            | CommandId::SaveProfileAs
            | CommandId::RenameProfile
            | CommandId::DeleteProfile
            | CommandId::ExportProfile
            | CommandId::ImportProfile => {
                self.base
                    .profile_command(&mut self.view, id, None, Pending::Profile);
            }
            CommandId::ExportCliConfig => self.base.ask(
                &mut self.view,
                Ask::Save(FileKind::CliConfig),
                Pending::ExportCli,
            ),
            other => {
                // Text-field commands run in the view.
                self.base.shared_command(&mut self.view, other);
            }
        }
        crate::parts::mark("command");
        self.refresh();
        crate::parts::mark("refresh");
    }

    /// Adds files and walked folders at the drop position `at`, or at the
    /// end; the walk runs on a worker and Cancel stops it. Ignored while
    /// another add or a Test Connection runs.
    pub fn add_paths(&mut self, paths: Vec<PathBuf>, at: Option<usize>) {
        if self.op.is_some() || paths.is_empty() {
            return;
        }
        let room = MAX_ROWS.saturating_sub(self.table.rows().len());
        let Some((seq, token)) = self.begin_op() else {
            return;
        };
        let started = self
            .base
            .tasks
            .start(Site::SendAddPaths, Some(token), move |token| {
                let (items, errors) = sender::collect(&paths, room, token);
                let rows = items
                    .into_iter()
                    .map(|i| {
                        let size = std::fs::metadata(&i.path).map_or(0, |m| m.len());
                        (i, size, Source::File)
                    })
                    .collect();
                Some(SendMsg::Added(Add {
                    seq: Some(seq),
                    at,
                    rows,
                    errors,
                    done: 0,
                }))
            });
        self.base.started(&mut self.view, started);
        self.refresh();
    }

    /// Queues the Text tab as one row, written to a file on a worker.
    pub fn queue_text(&mut self, text: String) {
        if self.command_state(CommandId::QueueText).is_err() || text.len() > MAX_TEXT {
            return;
        }
        let dir = self.base.settings.dir.join(TEXT_DIR);
        let started = self.base.tasks.start(Site::SendQueueText, None, move |_| {
            let (rows, errors) = match write_text(&dir, &text) {
                Ok((item, size)) => {
                    let path = item.path.clone();
                    (vec![(item, size, Source::Text(path))], Vec::new())
                }
                Err(e) => (Vec::new(), vec![e]),
            };
            Some(SendMsg::Added(Add {
                seq: None,
                at: None,
                rows,
                errors,
                done: 0,
            }))
        });
        self.base.started(&mut self.view, started);
        self.refresh();
    }

    /// Moves the rows at `indices` to the drop line before row `to`.
    pub fn drag(&mut self, indices: &[usize], to: usize) {
        let order = self.table.drag(indices, to);
        crate::parts::mark("table");
        self.after_move(&order);
        self.refresh();
        crate::parts::mark("refresh");
    }

    fn moved(&mut self, op: fn(&mut super::table::Table) -> Vec<Range<usize>>) {
        let order = op(&mut self.table);
        crate::parts::mark("table");
        self.after_move(&order);
    }

    fn after_move(&mut self, order: &[Range<usize>]) {
        if !order.is_empty() {
            self.sync_queue();
        }
        crate::parts::mark("queue");
        self.render_moved(order);
        if let [one] = self.table.selected() {
            let text = catalog::moved_to(one.saturating_add(1), self.table.rows().len());
            self.view.request(Request::Announce(text));
        }
        crate::parts::mark("announce");
    }

    /// Removes the selected rows, canceling those in transfer first. Rows
    /// in transfer leave the table now; their text files go when the
    /// delivery ends.
    fn delete_selected(&mut self) {
        let mut orphans = Vec::new();
        if let Some(b) = &self.batch {
            for i in self.table.selected() {
                let Some(row) = self.table.rows().get(*i) else {
                    continue;
                };
                if row.state.in_transfer() {
                    b.cancel_row(row.id);
                    let text = match &row.source {
                        Source::Text(p) => Some(p.clone()),
                        Source::File => None,
                    };
                    self.orphans.push((row.id, text));
                    orphans.push(*i);
                }
            }
        }
        let (_, ranges) = self.table.remove(&orphans);
        if !ranges.is_empty() {
            self.view.rows_removed(&ranges);
        }
        let free = self.table.selected().to_vec();
        self.removed(&free);
    }

    /// Starts a cancelable operation: its generation and token.
    fn begin_op(&mut self) -> Option<(u64, qconvoy_core::cancel::CancelToken)> {
        match self.base.tasks.run() {
            Ok(run) => {
                self.op_gen = self.op_gen.wrapping_add(1);
                let token = run.token().clone();
                self.op = Some(run);
                Some((self.op_gen, token))
            }
            Err(e) => {
                self.base.fail(&mut self.view, e.to_string());
                None
            }
        }
    }

    /// Inserts a chunk of an add's rows per UI task ([`chunk_len`]): the
    /// rest is posted again, so the loop paints and takes input between
    /// chunks. Cancel drops the chunks not yet inserted.
    pub(super) fn added(&mut self, add: Add) {
        let Add {
            seq,
            at,
            mut rows,
            errors,
            done,
        } = add;
        if seq.is_some_and(|g| g != self.op_gen) {
            // Canceled: drop the rows, and a Text tab file with them.
            let texts = rows
                .into_iter()
                .filter_map(|(_, _, s)| match s {
                    Source::Text(p) => Some(p),
                    Source::File => None,
                })
                .collect();
            self.remove_texts(texts);
            return;
        }
        // Draining the front shifts the rest within its allocation; a
        // `split_off` copies it into a new one on every chunk.
        let chunk: Vec<_> = rows.drain(..rows.len().min(chunk_len(done))).collect();
        let rest = rows;
        crate::parts::mark("split");
        let count = chunk.len();
        let first = self.table.insert(at.unwrap_or(usize::MAX), chunk);
        crate::parts::mark("table");
        self.sync_queue();
        crate::parts::mark("queue");
        self.render_inserted(first, count);
        let done = done.saturating_add(count);
        if !rest.is_empty() {
            self.base.tasks.poster().post(SendMsg::Added(Add {
                seq,
                at: at.map(|_| first.saturating_add(count)),
                rows: rest,
                errors,
                done,
            }));
            crate::parts::mark("post");
            return;
        }
        if seq.is_some() {
            self.op = None;
        }
        errors.iter().for_each(|e| warn!("{e}"));
        let text = match errors.first() {
            Some(first) => catalog::added_with_errors(done, errors.len(), first),
            None => catalog::added(done),
        };
        self.base.set_status(&mut self.view, text);
    }

    pub(super) fn read_key(&mut self) {
        self.base.key = None;
        self.base.key_gen = self.base.key_gen.wrapping_add(1);
        self.view.set_fingerprint(None);
        let Some(path) = self.base.fields.key_file.clone() else {
            return;
        };
        let seq = self.base.key_gen;
        let started = self.base.tasks.start(Site::SendReadKey, None, move |_| {
            Some(SendMsg::KeyRead {
                seq,
                result: read_key(&path),
            })
        });
        self.base.started(&mut self.view, started);
    }

    pub(super) fn key_read(&mut self, result: Result<KeyInfo, String>) {
        match result {
            Ok(key) => self.base.key_loaded(&mut self.view, key),
            Err(e) => self.base.key_failed(&mut self.view, e),
        }
    }

    fn show_key(&mut self) {
        match (&self.base.fields.key_file, &self.base.key) {
            (Some(path), _) => {
                let path = path.clone();
                let started = self.base.tasks.start(Site::SendShowKey, None, move |_| {
                    Some(SendMsg::KeyText(
                        read_key(&path).map(|k| Secret(k.psk.to_key_text())),
                    ))
                });
                self.base.started(&mut self.view, started);
            }
            (None, Some(key)) => {
                let text = Secret(key.psk.to_key_text());
                self.view.request(Request::ShowKeyText(text));
            }
            (None, None) => {}
        }
    }

    fn send(&mut self) {
        let (Some(peer), Some(psk)) = (
            self.base.fields.peer(),
            self.base.key.as_ref().map(|k| k.psk.clone()),
        ) else {
            return;
        };
        let outbox = sender::default_outbox(&self.base.settings.dir, &peer);
        self.requeue_canceled();
        self.batch_gen = self.batch_gen.wrapping_add(1);
        let started = Batch::start(
            &self.base.tasks,
            &self.engine,
            self.batch_gen,
            (peer, psk, outbox),
            usize::from(self.base.fields.sessions),
            self.queued_items(),
        );
        match started {
            Ok(b) => {
                self.batch = Some(b);
                self.batch_status();
            }
            Err(e) => self.base.fail(&mut self.view, e.to_string()),
        }
    }

    fn test_connection(&mut self) {
        let (Some(peer), Some(key)) = (self.base.fields.peer(), &self.base.key) else {
            return;
        };
        let psk = key.psk.clone();
        let engine = std::sync::Arc::clone(&self.engine);
        let Some((seq, token)) = self.begin_op() else {
            return;
        };
        self.base
            .set_status(&mut self.view, catalog::connecting(&peer));
        let started = self
            .base
            .tasks
            .start(Site::SendTestConnection, Some(token), move |token| {
                Some(SendMsg::Tested {
                    seq,
                    result: engine.test(&peer, &psk, token),
                })
            });
        if started.is_ok() {
            self.last_link = Connection::Pending;
        }
        self.base.started(&mut self.view, started);
    }

    fn cancel(&mut self) {
        if let Some(op) = self.op.take() {
            op.cancel();
            // A test is the only operation that sets Pending.
            if self.last_link == Connection::Pending {
                self.last_link = Connection::Idle;
            }
            self.op_gen = self.op_gen.wrapping_add(1);
            self.base
                .set_status(&mut self.view, catalog::text(Text::Canceled).to_string());
        }
        if let Some(b) = &mut self.batch {
            b.cancel();
            b.canceled = true;
        }
        if self.base.checking {
            self.base.cancel_update();
        }
    }

    /// Removes Text tab files a previous run left behind: those modified
    /// before now.
    pub(super) fn remove_stale_text(&mut self) {
        let dir = self.base.settings.dir.join(TEXT_DIR);
        let now = std::time::SystemTime::now();
        let started = self.base.tasks.start(Site::SendRemoveText, None, move |_| {
            let stale: Vec<PathBuf> = std::fs::read_dir(&dir)
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| {
                    e.metadata()
                        .is_ok_and(|m| m.is_file() && m.modified().is_ok_and(|t| t < now))
                })
                .map(|e| e.path())
                .collect();
            remove_texts(&stale);
            None
        });
        if let Err(e) = started {
            warn!("{e}");
        }
    }

    pub(super) fn answered(&mut self, pending: Pending, answer: Answer) {
        match (pending, answer) {
            (Pending::Profile(ask), answer) => {
                self.base.profile_answer(&mut self.view, ask, answer)
            }
            (Pending::AddFiles, Answer::Paths(paths)) => self.add_paths(paths, None),
            (Pending::AddFolder, Answer::Path(path)) => self.add_paths(vec![path], None),
            (Pending::KeyFile, Answer::Path(path)) => self.set_key_file(Some(path)),
            (Pending::ExportCli, Answer::Path(path)) => self.export_cli(path),
            (Pending::EnterKey, Answer::Secret(text)) => match Psk::parse(&text) {
                Ok(psk) => self.base.ask(
                    &mut self.view,
                    Ask::Save(FileKind::Key),
                    Pending::SaveKey(psk),
                ),
                Err(_) => self.base.set_status(
                    &mut self.view,
                    catalog::text(Text::KeyTextInvalid).to_string(),
                ),
            },
            (Pending::KeyForProfile, Answer::Secret(text)) => match Psk::parse(&text) {
                Ok(psk) => {
                    let fingerprint = psk.fingerprint().to_string();
                    self.key_read(Ok(KeyInfo { psk, fingerprint }));
                }
                Err(_) => self.base.set_status(
                    &mut self.view,
                    catalog::text(Text::KeyTextInvalid).to_string(),
                ),
            },
            (Pending::SaveKey(psk), Answer::Path(path)) => {
                self.base.key_gen = self.base.key_gen.wrapping_add(1);
                let seq = self.base.key_gen;
                let started = self.base.tasks.start(Site::SendWriteKey, None, move |_| {
                    let result = qconvoy_core::keyfile::write_key_file(&path, &psk)
                        .map_err(|e| format!("{}: {e}", escape::path(&path)))
                        .map(|()| {
                            let fingerprint = psk.fingerprint().to_string();
                            (path, KeyInfo { psk, fingerprint })
                        });
                    Some(SendMsg::KeyWritten { seq, result })
                });
                self.base.started(&mut self.view, started);
            }
            _ => {}
        }
    }

    /// Opens the key file chooser.
    pub fn browse_key(&mut self) {
        if self.command_state(CommandId::EnterKey).is_ok() {
            self.base
                .ask(&mut self.view, Ask::Open(FileKind::Key), Pending::KeyFile);
        }
    }

    /// True while a row is in transfer.
    pub fn transferring(&self) -> bool {
        self.table.rows().iter().any(|r| {
            matches!(
                r.state,
                RowState::Connecting | RowState::Sending { .. } | RowState::AwaitingAck
            )
        })
    }
}

/// The rows the next chunk of an add inserts after `done` rows:
/// [`ADD_FIRST`], then as many as are in, up to [`ADD_CHUNK`].
pub(super) fn chunk_len(done: usize) -> usize {
    done.clamp(ADD_FIRST, ADD_CHUNK)
}
