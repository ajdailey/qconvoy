//! State and operations both controllers share: the settings files, the
//! profile list and its dialogs, theme and zoom, the key read, dialogs in
//! flight. Each controller embeds one [`Base`].

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use log::warn;
use qconvoy_core::escape;
use qconvoy_core::keyfile::read_key_file;
use qconvoy_core::settings::Settings;
use qconvoy_core::workers::StillRunning;
use qconvoy_proto::key::Psk;

use crate::about::Runtime;
use crate::catalog::{self, Text};
use crate::connection::Connection;
use crate::fields::Fields;
use crate::flush::Flush;
use crate::keymap::{CommandId, Program};
use crate::last;
use crate::prefs::{self, Prefs, Theme, WindowSize};
use crate::profiles::{self, Profile, ProfileId, Profiles, Stored};
use crate::tasks::{Site, Tasks};
use crate::update::{Fetch, Found, Install};
use crate::view::{Answer, Ask, AskId, Request, WindowView};

/// Zoom steps in percent; zoom is not stored.
pub const ZOOM: [u16; 9] = [50, 67, 80, 90, 100, 110, 125, 150, 200];
const ZOOM_DEFAULT: usize = 4;

/// What a program loads before its window exists.
pub struct Startup<F: Fields> {
    /// The settings directory.
    pub settings: Settings,
    /// The program settings file.
    pub prefs: Prefs,
    /// The profiles.
    pub profiles: Profiles<F>,
    /// The update check's HTTPS client.
    pub fetch: Arc<dyn Fetch>,
    /// Toolkit and OS facts for About; the frontend sets them.
    pub runtime: Runtime,
}

/// Loads the settings and profile files of `program` on the calling thread,
/// before the first window, logging one warning per problem.
pub fn load<F: Fields>(program: Program, settings: Settings) -> Startup<F> {
    let (prefs, warning) = prefs::load(&prefs::path(&settings, program));
    let (profiles, warnings) = Profiles::load(&profiles::path(&settings, program), &settings);
    warning
        .iter()
        .chain(warnings.iter())
        .for_each(|w| warn!("{w}"));
    Startup {
        settings,
        prefs,
        profiles,
        fetch: crate::update::https(),
        runtime: Runtime::default(),
    }
}

/// A key read for use, without key material in its text.
pub struct KeyInfo {
    /// The key.
    pub psk: Psk,
    /// Its fingerprint.
    pub fingerprint: String,
}

impl std::fmt::Debug for KeyInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "KeyInfo({})", self.fingerprint)
    }
}

/// Reads the key file at `path`, logging its warnings. Runs on a worker.
pub fn read_key(path: &Path) -> Result<KeyInfo, String> {
    let (psk, warnings) = read_key_file(path).map_err(|e| e.to_string())?;
    warnings.iter().for_each(|w| warn!("{w}"));
    let fingerprint = psk.fingerprint().to_string();
    Ok(KeyInfo { psk, fingerprint })
}

/// How a controller's close ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CloseReport {
    /// Threads still running when the bound expired.
    pub still_running: Vec<String>,
    /// Threads that ended in a panic.
    pub panicked: Vec<String>,
}

impl CloseReport {
    /// True when every thread ended inside the bound without a panic.
    pub fn is_clean(&self) -> bool {
        self.still_running.is_empty() && self.panicked.is_empty()
    }
}

/// Results of the shared workers.
#[derive(Debug)]
pub enum BaseEvent<F> {
    /// A settings, profiles or debug log file write failed.
    SaveFailed(String),
    /// An update check ended.
    UpdateChecked {
        /// Check generation.
        seq: u64,
        /// Started from the Help menu or the update dialog, not at startup.
        manual: bool,
        /// The channel checked.
        channel: crate::prefs::Channel,
        /// What it found, or why not.
        result: Result<Found, String>,
        /// How this copy was installed, read from the package marker.
        install: Install,
    },
    /// A profile was exported to this path.
    Exported(Result<PathBuf, String>),
    /// An export file was read.
    Imported(Result<(Profile<F>, Vec<String>), String>),
    /// The log folder exists, or the reason it could not be created.
    LogFolder(Result<PathBuf, String>),
}

/// A dialog in flight about profiles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileAsk {
    /// Save Profile As: the name.
    SaveAs,
    /// Rename Profile: the new name.
    Rename(ProfileId),
    /// Delete Profile: the confirmation.
    Delete(ProfileId),
    /// Export Profile: the file.
    Export(ProfileId),
    /// Import Profile: the file.
    Import,
}

/// What an open dialog answers.
enum Purpose<P> {
    /// The program's own dialog.
    Program(P),
    /// The update dialog; Yes opens this release page.
    Update(Option<String>),
}

/// The shared part of a controller.
pub struct Base<M: Send + 'static, F: Fields, P> {
    pub program: Program,
    pub tasks: Tasks<M>,
    pub settings: Settings,
    pub prefs: Prefs,
    pub profiles: Profiles<F>,
    pub fields: F,
    pub key: Option<KeyInfo>,
    /// Generation of the key read; a result of an older read is dropped.
    pub key_gen: u64,
    /// The status text of the last failed key load, cleared by a later load.
    key_error: Option<String>,
    pub status: String,
    /// The indicator state the view shows; `None` before the first render.
    shown_connection: Option<Connection>,
    pub fetch: Arc<dyn Fetch>,
    /// Set from the package marker by each update check.
    pub install: Install,
    pub runtime: Runtime,
    /// Generation of the update check; `checking` while one runs.
    pub update_gen: u64,
    pub checking: bool,
    wrap: fn(BaseEvent<F>) -> M,
    prefs_flush: Flush<Prefs>,
    profiles_flush: Flush<Stored<F::Disk>>,
    zoom: usize,
    next_ask: u64,
    pending: Option<(AskId, Purpose<P>)>,
}

mod help_ops;
mod key_ops;
mod profile_ops;

fn writer<T: Send + 'static>(
    site: Site,
    path: PathBuf,
    save: fn(&Path, &T) -> std::io::Result<()>,
) -> Flush<T> {
    Flush::new(
        site,
        Arc::new(move |value: &T| {
            save(&path, value).map_err(|e| {
                let text = format!("{}: {e}", escape::path(&path));
                warn!("{text}");
                text
            })
        }),
    )
}

impl<M: Send + 'static, F: Fields, P> Base<M, F, P> {
    pub fn new(
        program: Program,
        mut startup: Startup<F>,
        tasks: Tasks<M>,
        wrap: fn(BaseEvent<F>) -> M,
    ) -> Self {
        let fields = match &startup.prefs.last {
            Some(table) => {
                let mut warnings = Vec::new();
                let fields = last::from_table(table, &startup.settings, &mut warnings);
                warnings.iter().for_each(|w| warn!("{w}"));
                // The switcher never names a profile the fields do not match.
                if startup
                    .profiles
                    .selected()
                    .is_some_and(|p| p.fields != fields)
                {
                    startup.profiles.deselect();
                }
                fields
            }
            None => startup
                .profiles
                .selected()
                .map(|p| p.fields.clone())
                .unwrap_or_default(),
        };
        let prefs_flush = writer(
            Site::SavePrefs,
            prefs::path(&startup.settings, program),
            prefs::save,
        );
        let profiles_flush = writer(
            Site::SaveProfiles,
            profiles::path(&startup.settings, program),
            |path, stored: &Stored<F::Disk>| stored.save(path),
        );
        Base {
            program,
            tasks,
            settings: startup.settings,
            prefs: startup.prefs,
            profiles: startup.profiles,
            fields,
            key: None,
            key_gen: 0,
            key_error: None,
            status: catalog::text(Text::Ready).to_string(),
            shown_connection: None,
            fetch: startup.fetch,
            install: Install::Standalone,
            runtime: startup.runtime,
            update_gen: 0,
            checking: false,
            wrap,
            prefs_flush,
            profiles_flush,
            zoom: ZOOM_DEFAULT,
            next_ask: 0,
            pending: None,
        }
    }

    pub fn busy(&self) -> bool {
        self.tasks.busy_count() > 0
    }

    /// Opens `ask` for `purpose`, replacing any dialog in flight.
    pub fn ask(&mut self, view: &mut dyn WindowView, ask: Ask, purpose: P) {
        self.open(view, ask, Purpose::Program(purpose));
    }

    fn open(&mut self, view: &mut dyn WindowView, ask: Ask, purpose: Purpose<P>) {
        self.next_ask = self.next_ask.wrapping_add(1);
        let id = AskId(self.next_ask);
        self.pending = Some((id, purpose));
        view.ask(id, ask);
    }

    /// The program's purpose of the dialog `id` with its answer; `None` for
    /// an older dialog or a shared one, which is answered here.
    pub fn take_answer(
        &mut self,
        view: &mut dyn WindowView,
        id: AskId,
        answer: Answer,
    ) -> Option<(P, Answer)> {
        match self.pending.take() {
            Some((open, Purpose::Program(p))) if open == id => Some((p, answer)),
            Some((open, Purpose::Update(url))) if open == id => {
                if let (Some(url), Answer::Yes) = (url, answer) {
                    view.request(Request::OpenUrl(url));
                }
                None
            }
            other => {
                self.pending = other;
                None
            }
        }
    }

    pub fn set_status(&mut self, view: &mut dyn WindowView, text: String) {
        view.set_status(&text);
        self.status = text;
    }

    /// Shows `state` on the indicator when it changed, announced unless it
    /// is the first state shown.
    pub fn set_connection(&mut self, view: &mut dyn WindowView, state: Connection) {
        if self.shown_connection != Some(state) {
            view.set_connection(state, self.shown_connection.is_some());
            self.shown_connection = Some(state);
        }
    }

    /// Logs `text` as a warning and shows it on the status line.
    pub fn fail(&mut self, view: &mut dyn WindowView, text: String) {
        warn!("{text}");
        self.set_status(view, text);
    }

    pub fn render(&self, view: &mut dyn WindowView) {
        view.set_theme(self.prefs.theme);
        view.set_zoom(self.zoom_percent());
        self.render_profiles(view);
        view.set_fingerprint(self.key.as_ref().map(|k| k.fingerprint.as_str()));
        view.set_status(&self.status);
        view.set_busy(self.busy());
    }

    pub fn render_profiles(&self, view: &mut dyn WindowView) {
        let names: Vec<String> = self
            .profiles
            .list()
            .iter()
            .map(|p| p.name.clone())
            .collect();
        let selected = self
            .profiles
            .selected()
            .and_then(|s| self.profiles.list().iter().position(|p| p.id == s.id));
        view.set_profiles(&names, selected);
    }

    pub fn zoom_percent(&self) -> u16 {
        ZOOM.get(self.zoom).copied().unwrap_or(100)
    }

    /// View commands; true when `id` was one.
    pub fn view_command(&mut self, view: &mut dyn WindowView, id: CommandId) -> bool {
        let theme = match id {
            CommandId::ThemeLight => Theme::Light,
            CommandId::ThemeDark => Theme::Dark,
            CommandId::ThemeSystem => Theme::System,
            CommandId::ZoomIn | CommandId::ZoomOut | CommandId::ZoomReset => {
                self.zoom = match id {
                    CommandId::ZoomIn => self
                        .zoom
                        .saturating_add(1)
                        .min(ZOOM.len().saturating_sub(1)),
                    CommandId::ZoomOut => self.zoom.saturating_sub(1),
                    _ => ZOOM_DEFAULT,
                };
                view.set_zoom(self.zoom_percent());
                return true;
            }
            _ => return false,
        };
        self.prefs.theme = theme;
        view.set_theme(theme);
        self.save_prefs(view);
        true
    }

    pub fn resized(&mut self, size: WindowSize) {
        self.prefs.window = Some(size.clamped());
    }

    /// Publishes the settings for the coalesced writer.
    pub fn save_prefs(&mut self, view: &mut dyn WindowView) {
        let wrap = self.wrap;
        let started = self
            .prefs_flush
            .publish(&self.tasks, self.prefs.clone(), move |e| {
                wrap(BaseEvent::SaveFailed(e))
            });
        if let Err(e) = started {
            self.fail(view, e.to_string());
        }
    }

    /// Publishes the profiles for the coalesced writer.
    pub fn save_profiles(&mut self, view: &mut dyn WindowView) {
        let wrap = self.wrap;
        let stored = self.profiles.stored(&self.settings);
        let started = self
            .profiles_flush
            .publish(&self.tasks, stored, move |e| wrap(BaseEvent::SaveFailed(e)));
        if let Err(e) = started {
            self.fail(view, e.to_string());
        }
    }

    /// True while a settings or profiles write is due or running.
    #[cfg(test)]
    pub fn saving(&self) -> bool {
        self.prefs_flush.pending() || self.profiles_flush.pending()
    }

    /// Shows a refused start and the busy state.
    pub fn started(
        &mut self,
        view: &mut dyn WindowView,
        r: Result<(), qconvoy_core::workers::SpawnError>,
    ) {
        if let Err(e) = r {
            self.fail(view, e.to_string());
        }
        view.set_busy(self.busy());
    }

    /// Selects the profile `index` and loads its fields; `None` when there
    /// is no such profile.
    pub fn switch(&mut self, view: &mut dyn WindowView, index: usize) -> Option<()> {
        let id = self.profiles.list().get(index)?.id.clone();
        self.profiles.select(&id).ok()?;
        self.fields = self.profiles.get(&id)?.fields.clone();
        self.key = None;
        self.key_gen = self.key_gen.wrapping_add(1);
        view.set_fingerprint(None);
        self.render_profiles(view);
        self.save_profiles(view);
        Some(())
    }

    /// Publishes the settings with the last-used fields, then closes every
    /// worker within `bound`; a settings or profiles write still due runs at
    /// once inside the bound. Call after the window is hidden.
    pub fn close(&mut self, bound: Duration) -> CloseReport {
        // The window size and the last-used fields are published only here;
        // the close cancels the writers' wait, so every write left runs
        // inside the bound.
        match last::to_table(&self.fields, &self.settings) {
            Ok(table) => self.prefs.last = Some(table),
            Err(e) => warn!("{e}"),
        }
        let wrap = self.wrap;
        let published = self
            .prefs_flush
            .publish(&self.tasks, self.prefs.clone(), move |e| {
                wrap(BaseEvent::SaveFailed(e))
            });
        if let Err(e) = published {
            warn!("{e}");
        }
        crate::parts::mark("publish");
        let still_running = match self.tasks.close(bound) {
            Ok(()) => Vec::new(),
            Err(StillRunning(names)) => names,
        };
        crate::parts::mark("join");
        let panicked = self.tasks.take_panicked();
        still_running
            .iter()
            .for_each(|n| warn!("thread {n} still running after {} ms", bound.as_millis()));
        panicked
            .iter()
            .for_each(|n| warn!("thread {n} ended in a panic"));
        CloseReport {
            still_running,
            panicked,
        }
    }
}
