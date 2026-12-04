//! Profiles: the named connection list of each program, in its own file in
//! the settings directory.
//!
//! Each profile has a stable id; the selection is stored by id. At load an
//! entry with a malformed or repeated id, or an invalid name, is dropped
//! with a warning, entries past [`MAX_PROFILES`] are dropped, and a
//! selection naming no entry is cleared. The file follows the program
//! settings file rules: over 1 MiB, unparsable or of an unknown version, it
//! is kept as `<name>.invalid` and an empty list loads. Export writes one
//! entry with absolute paths; Import adds an entry whose id is new and skips
//! one already present.

use std::io;
use std::path::{Path, PathBuf};

use qconvoy_core::config::{MAX_CONFIG, load_file, save_file, set_aside};
use qconvoy_core::durable::read_capped;
use qconvoy_core::escape;
use qconvoy_core::settings::{Mode, Settings};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::fields::Fields;
use crate::keymap::Program;

/// The file version this build reads and writes.
pub const VERSION: u32 = 1;
/// The most profiles one program keeps.
pub const MAX_PROFILES: usize = 256;
/// The longest profile name, in characters.
pub const MAX_NAME: usize = 100;

/// A profile's stable id: 16 lowercase hexadecimal digits.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProfileId(String);

impl ProfileId {
    /// A new id from the operating system's random source.
    pub fn fresh() -> io::Result<ProfileId> {
        let bytes = qconvoy_core::clock::random_key()?;
        Ok(ProfileId(
            bytes.iter().take(8).map(|b| format!("{b:02x}")).collect(),
        ))
    }

    /// `text` as an id, when it has the id form.
    pub fn parse(text: &str) -> Option<ProfileId> {
        let ok = text.len() == 16 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        ok.then(|| ProfileId(text.to_string()))
    }

    /// The id text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile<F> {
    /// Stable id.
    pub id: ProfileId,
    /// Name shown in the switcher.
    pub name: String,
    /// Connection fields.
    pub fields: F,
}

/// Why a profile operation was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileError {
    /// [`MAX_PROFILES`] profiles exist.
    Full,
    /// The name is empty after trimming.
    NameEmpty,
    /// The name is longer than [`MAX_NAME`] or holds a control or format
    /// character.
    NameInvalid,
    /// Another profile has this name.
    NameTaken,
    /// No profile has this id.
    Unknown,
}

#[derive(Deserialize, Serialize)]
#[serde(bound(serialize = "D: Serialize", deserialize = "D: DeserializeOwned"))]
struct EntryDisk<D> {
    id: String,
    name: String,
    #[serde(flatten)]
    fields: D,
}

/// The stored form of a profile list, written by a worker.
#[derive(Deserialize, Serialize)]
#[serde(
    default,
    bound(serialize = "D: Serialize", deserialize = "D: DeserializeOwned")
)]
pub struct Stored<D> {
    version: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    selected: Option<String>,
    #[serde(rename = "profile")]
    entries: Vec<EntryDisk<D>>,
}

impl<D> Default for Stored<D> {
    fn default() -> Stored<D> {
        Stored {
            version: VERSION,
            selected: None,
            entries: Vec::new(),
        }
    }
}

impl<D: Serialize> Stored<D> {
    /// Writes the list to `path` atomically.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        save_file(path, self)
    }
}

/// The profile file of `program` in `settings`.
pub fn path(settings: &Settings, program: Program) -> PathBuf {
    settings.dir.join(match program {
        Program::Send => "qconvoy-send-profiles.toml",
        Program::Receive => "qconvoy-receive-profiles.toml",
    })
}

/// `name` trimmed, when it is a valid profile name. `escape` changes a
/// control or format character (a bidirectional override included) and
/// doubles a backslash, so a name it changes otherwise is refused.
pub fn check_name(name: &str) -> Result<String, ProfileError> {
    let name = name.trim();
    if name.is_empty() {
        Err(ProfileError::NameEmpty)
    } else if name.chars().count() > MAX_NAME
        || escape::escape(name.as_bytes()) != name.replace('\\', "\\\\")
    {
        Err(ProfileError::NameInvalid)
    } else {
        Ok(name.to_string())
    }
}

/// One program's profiles and the selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profiles<F> {
    list: Vec<Profile<F>>,
    selected: Option<ProfileId>,
}

impl<F: Fields> Default for Profiles<F> {
    fn default() -> Profiles<F> {
        Profiles {
            list: Vec::new(),
            selected: None,
        }
    }
}

impl<F: Fields> Profiles<F> {
    /// Reads `path`, returning the list and one warning per dropped value.
    pub fn load(path: &Path, settings: &Settings) -> (Profiles<F>, Vec<String>) {
        let (stored, warning): (Stored<F::Disk>, _) = load_file(path);
        let mut warnings: Vec<String> = warning.into_iter().collect();
        if warnings.is_empty() && stored.version != VERSION {
            let why = format!("version {} is not {VERSION}", stored.version);
            warnings.push(set_aside(path, &why));
            return (Profiles::default(), warnings);
        }
        let mut profiles = Profiles::default();
        for entry in stored.entries {
            match profiles.entry_from_disk(entry, settings, &mut warnings) {
                Ok(p) if profiles.list.len() < MAX_PROFILES => profiles.list.push(p),
                Ok(p) => warnings.push(format!("profile {} dropped: over {MAX_PROFILES}", p.id.0)),
                Err(w) => warnings.push(w),
            }
        }
        profiles.selected = stored
            .selected
            .and_then(|s| ProfileId::parse(&s))
            .filter(|id| profiles.get(id).is_some());
        (profiles, warnings)
    }

    fn entry_from_disk(
        &self,
        entry: EntryDisk<F::Disk>,
        settings: &Settings,
        warnings: &mut Vec<String>,
    ) -> Result<Profile<F>, String> {
        let shown = escape::escape(entry.id.as_bytes());
        let id =
            ProfileId::parse(&entry.id).ok_or(format!("profile id {shown} dropped: malformed"))?;
        if self.get(&id).is_some() {
            return Err(format!("profile id {shown} dropped: repeated"));
        }
        let name = check_name(&entry.name)
            .map_err(|_| format!("profile {shown} dropped: invalid name"))?;
        let fields = F::from_disk(entry.fields, settings, warnings);
        Ok(Profile { id, name, fields })
    }

    /// The stored form for `settings`, for a worker to save.
    pub fn stored(&self, settings: &Settings) -> Stored<F::Disk> {
        Stored {
            version: VERSION,
            selected: self.selected.as_ref().map(|id| id.0.clone()),
            entries: self
                .list
                .iter()
                .map(|p| entry_to_disk(p, settings))
                .collect(),
        }
    }

    /// Every profile, in switcher order.
    pub fn list(&self) -> &[Profile<F>] {
        &self.list
    }

    /// The profile with `id`.
    pub fn get(&self, id: &ProfileId) -> Option<&Profile<F>> {
        self.list.iter().find(|p| &p.id == id)
    }

    /// The selected profile.
    pub fn selected(&self) -> Option<&Profile<F>> {
        self.selected.as_ref().and_then(|id| self.get(id))
    }

    /// Selects `id`.
    pub fn select(&mut self, id: &ProfileId) -> Result<(), ProfileError> {
        self.get(id).ok_or(ProfileError::Unknown)?;
        self.selected = Some(id.clone());
        Ok(())
    }

    /// Clears the selection; the list is unchanged.
    pub fn deselect(&mut self) {
        self.selected = None;
    }

    fn name_free(&self, name: &str, except: Option<&ProfileId>) -> bool {
        self.list
            .iter()
            .all(|p| Some(&p.id) == except || !p.name.eq_ignore_ascii_case(name))
    }

    /// Adds a profile under the new id `id`, selected.
    pub fn add(&mut self, id: ProfileId, name: &str, fields: F) -> Result<(), ProfileError> {
        let name = check_name(name)?;
        if self.list.len() >= MAX_PROFILES {
            return Err(ProfileError::Full);
        }
        if !self.name_free(&name, None) {
            return Err(ProfileError::NameTaken);
        }
        self.selected = Some(id.clone());
        self.list.push(Profile { id, name, fields });
        Ok(())
    }

    /// Renames `id`.
    pub fn rename(&mut self, id: &ProfileId, name: &str) -> Result<(), ProfileError> {
        let name = check_name(name)?;
        if !self.name_free(&name, Some(id)) {
            return Err(ProfileError::NameTaken);
        }
        let p = self
            .list
            .iter_mut()
            .find(|p| &p.id == id)
            .ok_or(ProfileError::Unknown)?;
        p.name = name;
        Ok(())
    }

    /// Replaces the fields of `id`.
    pub fn update(&mut self, id: &ProfileId, fields: F) -> Result<(), ProfileError> {
        let p = self
            .list
            .iter_mut()
            .find(|p| &p.id == id)
            .ok_or(ProfileError::Unknown)?;
        p.fields = fields;
        Ok(())
    }

    /// Deletes `id`; a deleted selection is cleared.
    pub fn delete(&mut self, id: &ProfileId) -> Result<(), ProfileError> {
        let before = self.list.len();
        self.list.retain(|p| &p.id != id);
        if self.list.len() == before {
            return Err(ProfileError::Unknown);
        }
        if self.selected.as_ref() == Some(id) {
            self.selected = None;
        }
        Ok(())
    }

    /// Adds an imported profile when its id is new; a taken name gets a
    /// ` (n)` suffix. Returns false when the id is already present.
    pub fn import(&mut self, mut profile: Profile<F>) -> Result<bool, ProfileError> {
        if self.get(&profile.id).is_some() {
            return Ok(false);
        }
        if self.list.len() >= MAX_PROFILES {
            return Err(ProfileError::Full);
        }
        let base = profile.name.clone();
        let mut n: u32 = 2;
        while !self.name_free(&profile.name, None) {
            profile.name = format!("{base} ({n})");
            n = n.saturating_add(1);
        }
        self.list.push(profile);
        Ok(true)
    }
}

fn entry_to_disk<F: Fields>(p: &Profile<F>, settings: &Settings) -> EntryDisk<F::Disk> {
    EntryDisk {
        id: p.id.0.clone(),
        name: p.name.clone(),
        fields: p.fields.to_disk(settings),
    }
}

/// The export file of `profile`: that entry alone, paths absolute.
pub fn exported<F: Fields>(profile: &Profile<F>, settings: &Settings) -> Stored<F::Disk> {
    let as_given = Settings {
        mode: Mode::PerUser,
        ..settings.clone()
    };
    Stored {
        version: VERSION,
        selected: None,
        entries: vec![entry_to_disk(profile, &as_given)],
    }
}

/// Reads an export file: at most 1 MiB, exactly one valid entry. The file
/// is left as it is when it is refused. Relative paths in it resolve against
/// the settings base.
pub fn read_export<F: Fields>(
    path: &Path,
    settings: &Settings,
) -> Result<(Profile<F>, Vec<String>), String> {
    let shown = escape::path(path);
    let bytes = read_capped(path, MAX_CONFIG).map_err(|e| format!("{shown}: {e}"))?;
    let text = std::str::from_utf8(&bytes).map_err(|_| format!("{shown}: not UTF-8"))?;
    let stored: Stored<F::Disk> =
        toml::from_str(text).map_err(|e| format!("{shown}: {}", e.message()))?;
    if stored.version != VERSION {
        return Err(format!(
            "{shown}: version {} is not {VERSION}",
            stored.version
        ));
    }
    let mut entries = stored.entries.into_iter();
    let (Some(entry), None) = (entries.next(), entries.next()) else {
        return Err(format!("{shown}: not one profile"));
    };
    let mut warnings = Vec::new();
    let profile = Profiles::<F>::default().entry_from_disk(entry, settings, &mut warnings)?;
    Ok((profile, warnings))
}

#[cfg(test)]
mod tests;
