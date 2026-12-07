//! Commands both programs share: Help, settings folders, Quit, the update
//! check and the watchdog thread.

use std::sync::Arc;
use std::time::SystemTime;

use log::{info, warn};
use qconvoy_core::cancel::CancelToken;
use qconvoy_core::{escape, logfile};

use super::{Base, Purpose};
use crate::about::{About, ISSUES_URL};
use crate::catalog;
use crate::enablement::{Enabled, Reason};
use crate::fields::Fields;
use crate::keymap::CommandId;
use crate::prefs::Channel;
use crate::tasks::Site;
use crate::update::{self, Found, Install, version};
use crate::view::{Ask, Request, UpdateAsk, WindowView};
use crate::watchdog::{self, Breadcrumb, Probe};

impl<M: Send + 'static, F: Fields, P> Base<M, F, P> {
    /// Runs a command both programs share; false when `id` is not one.
    pub fn shared_command(&mut self, view: &mut dyn WindowView, id: CommandId) -> bool {
        match id {
            CommandId::ManageProfiles => view.request(Request::ManageProfiles),
            CommandId::DebugLogFile => {
                self.prefs.debug_log_file = !self.prefs.debug_log_file;
                self.save_prefs(view);
                self.set_log_file(view);
            }
            CommandId::OpenSettingsFolder => {
                view.request(Request::OpenFolder(self.settings.dir.clone()))
            }
            CommandId::OpenLogFolder => self.open_log_folder(view),
            CommandId::ReportIssue => view.request(Request::OpenUrl(ISSUES_URL.to_string())),
            CommandId::CheckForUpdates => self.check_updates(view, true),
            CommandId::About => {
                let about = About::new(self.program, &self.settings, &self.runtime);
                view.request(Request::About(about));
            }
            CommandId::Quit => view.request(Request::CloseWindow),
            other => return self.view_command(view, other),
        }
        true
    }

    /// Creates the log folder on a worker (owner-only on Unix), then opens
    /// it; a failure goes to the status line. No log exists before the
    /// debug log file is first turned on.
    fn open_log_folder(&mut self, view: &mut dyn WindowView) {
        let dir = self.settings.log_dir();
        let wrap = self.wrap;
        let started = self.tasks.start(Site::LogFolder, None, move |_| {
            let made = logfile::create_dir(&dir)
                .map(|()| dir.clone())
                .map_err(|e| catalog::open_failed(&escape::path(&dir), &e.to_string()));
            Some(wrap(super::BaseEvent::LogFolder(made)))
        });
        self.started(view, started);
    }

    /// Opens or stops the debug log file on a worker, per the setting.
    fn set_log_file(&mut self, view: &mut dyn WindowView) {
        let Some(logs) = crate::logs::get() else {
            return;
        };
        let on = self.prefs.debug_log_file;
        let wrap = self.wrap;
        let started = self.tasks.start(Site::LogFile, None, move |_| {
            logs.set_debug_file(on)
                .err()
                .map(|e| wrap(super::BaseEvent::SaveFailed(e)))
        });
        self.started(view, started);
    }

    /// The enabled state of a shared command; `Ok` for other commands.
    pub fn shared_state(&self, id: CommandId) -> Enabled {
        match id {
            CommandId::CheckForUpdates if self.checking => Err(Reason::Checking),
            _ => self.profile_state(id),
        }
    }

    /// Prunes old debug logs on a worker, and starts the update check when
    /// its setting is on.
    pub fn startup_upkeep(&mut self, view: &mut dyn WindowView) {
        let dir = self.settings.log_dir();
        let started = self.tasks.start(Site::LogPrune, None, move |_| {
            logfile::prune(&dir, SystemTime::now());
            None
        });
        self.started(view, started);
        if self.prefs.check_updates_at_startup {
            self.check_updates(view, false);
        }
    }

    /// Starts a check of the current channel; a check still running is
    /// superseded and its result dropped.
    fn check_updates(&mut self, view: &mut dyn WindowView, manual: bool) {
        self.update_gen = self.update_gen.wrapping_add(1);
        let seq = self.update_gen;
        let fetch = Arc::clone(&self.fetch);
        let channel = self.prefs.update_channel;
        let wrap = self.wrap;
        let install_dir = self.settings.install_dir.clone();
        let work = move |_: &_| {
            let install = update::installed(&install_dir);
            let result = update::check(&*fetch, channel, version::current());
            Some(wrap(super::BaseEvent::UpdateChecked {
                seq,
                manual,
                channel,
                result,
                install,
            }))
        };
        let started = if manual {
            self.tasks.start(Site::UpdateCheck, None, work)
        } else {
            self.tasks.start(Site::UpdateCheckStartup, None, work)
        };
        self.checking = started.is_ok();
        self.started(view, started);
    }

    /// Drops the running check's result; Cancel calls it.
    pub fn cancel_update(&mut self) {
        self.update_gen = self.update_gen.wrapping_add(1);
        self.checking = false;
    }

    pub(super) fn update_checked(
        &mut self,
        view: &mut dyn WindowView,
        seq: u64,
        manual: bool,
        channel: Channel,
        result: Result<Found, String>,
        install: Install,
    ) {
        if let Err(e) = &result {
            warn!("{}", update::failure_log(channel, e));
        }
        if seq != self.update_gen {
            return;
        }
        self.checking = false;
        self.install = install;
        // The check at startup opens the dialog only for a newer release.
        match (&result, manual) {
            (Ok(Found::Newer(r)), _) => info!("update check: {} is available", r.version),
            (Ok(Found::Current(v)), false) => {
                info!("update check: {v} is the newest");
                return;
            }
            (Err(_), false) => return,
            _ => {}
        }
        let managed = match self.install {
            Install::Managed(m) => Some(m),
            Install::Standalone => None,
        };
        let url = match (&result, managed) {
            (Ok(Found::Newer(r)), None) => Some(r.url.clone()),
            _ => None,
        };
        let ask = UpdateAsk {
            found: result,
            managed,
            at_startup: self.prefs.check_updates_at_startup,
            channel: self.prefs.update_channel,
        };
        self.open(view, Ask::Update(ask), Purpose::Update(url));
    }

    /// The update dialog's options changed. A new channel closes the dialog,
    /// which shows the old channel's result, and checks the new one.
    pub fn set_update_options(
        &mut self,
        view: &mut dyn WindowView,
        at_startup: bool,
        channel: Channel,
    ) {
        let changed = channel != self.prefs.update_channel;
        self.prefs.check_updates_at_startup = at_startup;
        self.prefs.update_channel = channel;
        self.save_prefs(view);
        if changed {
            view.request(Request::CloseUpdate);
            self.check_updates(view, true);
        }
    }

    /// Starts the watchdog thread: it posts a probe through `post`, which
    /// queues a UI-thread task calling [`Probe::ran`].
    pub fn start_watchdog(
        &mut self,
        view: &mut dyn WindowView,
        probe: Arc<Probe>,
        crumbs: Arc<Breadcrumb>,
        post: Arc<dyn Fn() + Send + Sync>,
    ) {
        let started = self.tasks.start(Site::Watchdog, None, move |token| {
            watchdog::watch(&probe, &crumbs, &*post, token);
            None
        });
        self.started(view, started);
    }

    /// Runs the view's `work` on a worker; it receives the owner's token,
    /// which the close cancels.
    pub fn start_view_render(
        &mut self,
        view: &mut dyn WindowView,
        work: Box<dyn FnOnce(&CancelToken) + Send>,
    ) {
        let started = self.tasks.start(Site::ViewRender, None, move |token| {
            work(token);
            None
        });
        self.started(view, started);
    }
}
