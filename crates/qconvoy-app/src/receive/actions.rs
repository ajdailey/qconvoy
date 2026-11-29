//! Receive commands, the receiver's start and stop, and the key files.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use qconvoy_core::escape;
use qconvoy_core::receiver::{Received, ReceiverSettings};
use qconvoy_proto::key::Psk;

use super::engine::Started;
use super::{Pending, ReceiveControl, ReceiveController, ReceiveMsg, STOP_BOUND, State};
use crate::base::{KeyInfo, read_key};
use crate::catalog::{self, Text};
use crate::keymap::CommandId;
use crate::tasks::{Run, Site};
use crate::view::{Ask, FileKind, ReceiveView, Request};

impl<V: ReceiveView> ReceiveController<V> {
    /// Runs a menu, button or palette command.
    pub fn command(&mut self, id: CommandId) {
        if self.command_state(id).is_err() {
            return;
        }
        match id {
            CommandId::Receive => self.start(),
            CommandId::Stop => self.stop(),
            CommandId::GenerateKey => self.base.ask(
                &mut self.view,
                Ask::Save(FileKind::Key),
                Pending::GenerateKey,
            ),
            CommandId::ExportKey => {
                self.base
                    .ask(&mut self.view, Ask::Save(FileKind::Key), Pending::ExportKey)
            }
            CommandId::ReceiveAtStartup => {
                self.base.prefs.receive_at_startup = !self.base.prefs.receive_at_startup;
                self.base.save_prefs(&mut self.view);
            }
            CommandId::ShowInFolder => {
                if let Some(row) = self.log.single() {
                    self.view.request(Request::ShowInFolder(row.path.clone()));
                }
            }
            CommandId::CopyPath => {
                if let Some(row) = self.log.single() {
                    self.view
                        .request(Request::CopyText(row.path.to_string_lossy().into_owned()));
                }
            }
            CommandId::RemoveFromLog => {
                let ids = self.log.remove_selected();
                self.view.received_removed(&ids);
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
            CommandId::ManageProfiles => self.view.request(Request::ManageProfiles),
            CommandId::DebugLogFile => {
                self.base.prefs.debug_log_file = !self.base.prefs.debug_log_file;
                self.base.save_prefs(&mut self.view);
            }
            CommandId::OpenSettingsFolder => {
                let dir = self.base.settings.dir.clone();
                self.view.request(Request::OpenFolder(dir));
            }
            CommandId::OpenLogFolder => {
                let dir = self.base.settings.log_dir();
                self.view.request(Request::OpenFolder(dir));
            }
            CommandId::Quit => self.view.request(Request::CloseWindow),
            other => {
                self.base.view_command(&mut self.view, other);
            }
        }
        self.refresh();
    }

    pub(super) fn switch(&mut self, index: usize) {
        if self.base.switch(&mut self.view, index).is_some() {
            self.view.set_fields(&self.base.fields);
            self.read_key();
        }
    }

    pub(super) fn read_key(&mut self) {
        self.base.key = None;
        self.base.key_gen = self.base.key_gen.wrapping_add(1);
        self.view.set_fingerprint(None);
        let Some(path) = self.base.fields.key_file.clone() else {
            return;
        };
        let seq = self.base.key_gen;
        let started = self.base.tasks.start(Site::ReceiveReadKey, None, move |_| {
            Some(ReceiveMsg::KeyRead {
                seq,
                result: read_key(&path),
            })
        });
        self.base.started(&mut self.view, started);
    }

    pub(super) fn key_read(&mut self, result: Result<KeyInfo, String>) {
        match result {
            Ok(key) => {
                self.view.set_fingerprint(Some(&key.fingerprint));
                self.base.key = Some(key);
                // The key read's own busy count may still be raised here.
                let ready = matches!(
                    self.control_state(ReceiveControl::Receive),
                    Ok(()) | Err(crate::enablement::Reason::Busy)
                );
                if std::mem::take(&mut self.start_when_keyed) && ready {
                    self.start();
                }
            }
            Err(e) => {
                self.start_when_keyed = false;
                self.base.fail(&mut self.view, e);
            }
        }
    }

    pub(super) fn start(&mut self) {
        let f = &self.base.fields;
        let (Some(bind), Some(port), Some(landing), Some(key)) =
            (f.bind, f.port, f.landing_dir.clone(), &self.base.key)
        else {
            return;
        };
        let mut settings = ReceiverSettings::new(SocketAddr::new(bind, port), landing);
        if let Some(staging) = &f.staging_dir {
            settings.staging_dir = staging.clone();
        }
        let run = match self.base.tasks.run() {
            Ok(run) => run,
            Err(e) => return self.base.fail(&mut self.view, e.to_string()),
        };
        self.run_gen = self.run_gen.wrapping_add(1);
        let seq = self.run_gen;
        let psk = key.psk.clone();
        let engine = Arc::clone(&self.engine);
        let workers = run.workers().clone();
        let post = self.base.tasks.poster();
        let on_received = Arc::new(move |r: Received| post.post(ReceiveMsg::Received(r)));
        let started = self.base.tasks.start(Site::ReceiveStart, None, move |_| {
            let result = engine.start(&settings, psk, &workers, on_received);
            Some(ReceiveMsg::Started { seq, result })
        });
        match started {
            Ok(()) => {
                self.state = State::Starting { seq, run };
                self.base
                    .set_status(&mut self.view, catalog::text(Text::Starting).into());
            }
            Err(e) => self.base.fail(&mut self.view, e.to_string()),
        }
        self.view.set_busy(self.base.busy());
    }

    pub(super) fn started(&mut self, seq: u64, result: Result<Started, String>) {
        let State::Starting { seq: g, .. } = &self.state else {
            return;
        };
        if *g != seq {
            return;
        }
        let State::Starting { run, .. } = std::mem::replace(&mut self.state, State::Stopped) else {
            return;
        };
        match result {
            Ok(s) => {
                let text = catalog::receiving(&s.address.to_string(), (s.transfers)());
                self.state = State::Running {
                    seq,
                    run,
                    address: s.address,
                    transfers: s.transfers,
                };
                self.base.set_status(&mut self.view, text);
            }
            Err(e) => {
                // The run may hold a landing thread from a partial start.
                self.stop_run(seq, run);
                self.base.fail(&mut self.view, e);
            }
        }
    }

    /// Stops the receiver: its run closes on a worker.
    pub(super) fn stop(&mut self) {
        let (seq, run) = match std::mem::replace(&mut self.state, State::Stopped) {
            State::Starting { seq, run } | State::Running { seq, run, .. } => (seq, run),
            other => {
                self.state = other;
                return;
            }
        };
        self.stop_run(seq, run);
    }

    fn stop_run(&mut self, seq: u64, run: Run) {
        run.cancel();
        self.state = State::Stopping { seq };
        self.base
            .set_status(&mut self.view, catalog::text(Text::Stopping).into());
        let started = self.base.tasks.start(Site::ReceiveStop, None, move |_| {
            Some(ReceiveMsg::Stopped {
                seq,
                result: run.close(STOP_BOUND),
            })
        });
        if let Err(e) = started {
            self.state = State::Stopped;
            self.base.fail(&mut self.view, e.to_string());
        }
        self.view.set_busy(self.base.busy());
    }

    pub(super) fn received(&mut self, r: Received) {
        let name = escape::escape(r.entry.landed_name.as_bytes());
        let time = self.time.format(r.entry.landed_ms);
        let (row, evicted) = self.log.push(time, name, r.entry.size, r.path);
        if let Some(id) = evicted {
            self.view.received_removed(&[id]);
        }
        self.view.received_added(&row);
        self.view
            .request(Request::Announce(catalog::received(&row.name)));
        if let State::Running {
            address, transfers, ..
        } = &self.state
        {
            let text = catalog::receiving(&address.to_string(), transfers());
            self.base.set_status(&mut self.view, text);
        }
    }

    pub(super) fn generate_key(&mut self, path: PathBuf) {
        self.base.key_gen = self.base.key_gen.wrapping_add(1);
        let seq = self.base.key_gen;
        let started = self
            .base
            .tasks
            .start(Site::ReceiveGenerateKey, None, move |_| {
                let result = qconvoy_core::clock::random_key()
                    .map(Psk::from_bytes)
                    .and_then(|psk| {
                        qconvoy_core::keyfile::write_key_file(&path, &psk).map(|()| psk)
                    })
                    .map(|psk| {
                        let fingerprint = psk.fingerprint().to_string();
                        (path.clone(), KeyInfo { psk, fingerprint })
                    })
                    .map_err(|e| format!("{}: {e}", escape::path(&path)));
                Some(ReceiveMsg::KeyWritten { seq, result })
            });
        self.base.started(&mut self.view, started);
    }

    pub(super) fn export_key(&mut self, to: PathBuf) {
        let Some(from) = self.base.fields.key_file.clone() else {
            return;
        };
        let started = self
            .base
            .tasks
            .start(Site::ReceiveExportKey, None, move |_| {
                let result = read_key(&from).and_then(|key| {
                    qconvoy_core::keyfile::write_key_file(&to, &key.psk)
                        .map(|()| to.clone())
                        .map_err(|e| format!("{}: {e}", escape::path(&to)))
                });
                Some(ReceiveMsg::KeyExported(result))
            });
        self.base.started(&mut self.view, started);
    }
}
