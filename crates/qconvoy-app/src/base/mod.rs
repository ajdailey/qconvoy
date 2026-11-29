//! State and operations both controllers share: the settings files, the
//! profile list and its dialogs, theme and zoom, the key read, dialogs in
//! flight. Each controller embeds one [`Base`].

use std::path::{Path, PathBuf};
use std::time::Duration;

use log::warn;
use qconvoy_core::escape;
use qconvoy_core::keyfile::read_key_file;
use qconvoy_core::settings::Settings;
use qconvoy_core::workers::StillRunning;
use qconvoy_proto::key::Psk;

use crate::catalog::{self, Text};
use crate::fields::Fields;
use crate::keymap::{CommandId, Program};
use crate::prefs::{self, Prefs, Theme, WindowSize};
use crate::profiles::{self, Profile, ProfileId, Profiles};
use crate::tasks::{Site, Tasks};
use crate::view::{Ask, AskId, WindowView};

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
    /// The program settings file was written.
    PrefsSaved(Result<(), String>),
    /// The profiles file was written.
    ProfilesSaved(Result<(), String>),
    /// A profile was exported to this path.
    Exported(Result<PathBuf, String>),
    /// An export file was read.
    Imported(Result<(Profile<F>, Vec<String>), String>),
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

/// One file written by one worker at a time. A change while a write is in
/// flight writes again when it ends, so the last state is the one on disk.
#[derive(Debug, Default)]
pub struct Saver {
    in_flight: bool,
    dirty: bool,
}

impl Saver {
    /// True when the caller starts a write now.
    fn want(&mut self) -> bool {
        if self.in_flight {
            self.dirty = true;
            false
        } else {
            self.in_flight = true;
            true
        }
    }

    /// The write ended; true when another is due.
    fn done(&mut self) -> bool {
        self.in_flight = false;
        std::mem::take(&mut self.dirty)
    }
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
    pub status: String,
    wrap: fn(BaseEvent<F>) -> M,
    prefs_saver: Saver,
    profiles_saver: Saver,
    zoom: usize,
    next_ask: u64,
    pending: Option<(AskId, P)>,
}

mod profile_ops;

impl<M: Send + 'static, F: Fields, P> Base<M, F, P> {
    pub fn new(
        program: Program,
        startup: Startup<F>,
        tasks: Tasks<M>,
        wrap: fn(BaseEvent<F>) -> M,
    ) -> Self {
        let fields = startup
            .profiles
            .selected()
            .map(|p| p.fields.clone())
            .unwrap_or_default();
        Base {
            program,
            tasks,
            settings: startup.settings,
            prefs: startup.prefs,
            profiles: startup.profiles,
            fields,
            key: None,
            key_gen: 0,
            status: catalog::text(Text::Ready).to_string(),
            wrap,
            prefs_saver: Saver::default(),
            profiles_saver: Saver::default(),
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
        self.next_ask = self.next_ask.wrapping_add(1);
        let id = AskId(self.next_ask);
        self.pending = Some((id, purpose));
        view.ask(id, ask);
    }

    /// The purpose of the dialog `id`; `None` for an older dialog.
    pub fn take_answer(&mut self, id: AskId) -> Option<P> {
        match self.pending.take() {
            Some((open, purpose)) if open == id => Some(purpose),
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

    /// Writes the settings file on a worker.
    pub fn save_prefs(&mut self, view: &mut dyn WindowView) {
        if !self.prefs_saver.want() {
            return;
        }
        let path = prefs::path(&self.settings, self.program);
        let snapshot = self.prefs.clone();
        let wrap = self.wrap;
        let started = self.tasks.start(Site::SavePrefs, None, move |_| {
            let r =
                prefs::save(&path, &snapshot).map_err(|e| format!("{}: {e}", escape::path(&path)));
            Some(wrap(BaseEvent::PrefsSaved(r)))
        });
        if let Err(e) = started {
            self.prefs_saver.done();
            self.fail(view, e.to_string());
        }
        view.set_busy(self.busy());
    }

    /// Writes the profiles file on a worker.
    pub fn save_profiles(&mut self, view: &mut dyn WindowView) {
        if !self.profiles_saver.want() {
            return;
        }
        let path = profiles::path(&self.settings, self.program);
        let stored = self.profiles.stored(&self.settings);
        let wrap = self.wrap;
        let started = self.tasks.start(Site::SaveProfiles, None, move |_| {
            let r = stored
                .save(&path)
                .map_err(|e| format!("{}: {e}", escape::path(&path)));
            Some(wrap(BaseEvent::ProfilesSaved(r)))
        });
        if let Err(e) = started {
            self.profiles_saver.done();
            self.fail(view, e.to_string());
        }
        view.set_busy(self.busy());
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

    /// Closes every worker within `bound`, then writes the settings and
    /// profile files on the calling thread. Call after the window is hidden.
    pub fn close(&mut self, bound: Duration) -> CloseReport {
        let still_running = match self.tasks.close(bound) {
            Ok(()) => Vec::new(),
            Err(StillRunning(names)) => names,
        };
        let panicked = self.tasks.take_panicked();
        still_running
            .iter()
            .for_each(|n| warn!("thread {n} still running after {} ms", bound.as_millis()));
        panicked
            .iter()
            .for_each(|n| warn!("thread {n} ended in a panic"));
        let prefs_path = prefs::path(&self.settings, self.program);
        if let Err(e) = prefs::save(&prefs_path, &self.prefs) {
            warn!("{}: {e}", escape::path(&prefs_path));
        }
        if self.profiles_saver.done() {
            let path = profiles::path(&self.settings, self.program);
            if let Err(e) = self.profiles.stored(&self.settings).save(&path) {
                warn!("{}: {e}", escape::path(&path));
            }
        }
        CloseReport {
            still_running,
            panicked,
        }
    }
}
