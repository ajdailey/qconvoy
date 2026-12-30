//! The connection fields of each program, as edited and as stored in a
//! profile. A profile holds the key FILE PATH only, never the key.
//!
//! Stored paths follow `qconvoy_core::settings`: written relative to the base
//! in explicit and portable mode when they lie under it, resolved against the
//! base when relative. A stored relative path with a `..`, root or prefix
//! component is dropped at load with a warning, so a profile cannot name a
//! path outside the base by a relative value.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::path::{Component, Path, PathBuf};

use qconvoy_core::allow::{AllowError, AllowList};
use qconvoy_core::escape;
use qconvoy_core::settings::Settings;
use serde::de::{DeserializeOwned, IgnoredAny};
use serde::{Deserialize, Deserializer, Serialize};

/// The default port of both programs.
pub const DEFAULT_PORT: u16 = 7655;
/// Send sessions: the default.
pub const DEFAULT_SESSIONS: u8 = 2;
/// Send sessions: the most.
pub const MAX_SESSIONS: u8 = 4;
/// Longest stored host name or address, in bytes.
pub const MAX_HOST: usize = 253;
/// Longest stored path, in bytes.
pub const MAX_PATH_TEXT: usize = 4096;

/// One program's fields, stored in a profile.
pub trait Fields: Clone + Default + PartialEq + std::fmt::Debug + Send + 'static {
    /// The stored form.
    type Disk: Serialize + DeserializeOwned + Default + Send;
    /// The stored form, paths written for `settings`.
    fn to_disk(&self, settings: &Settings) -> Self::Disk;
    /// The fields from their stored form. A value that fails its check is
    /// dropped with a warning naming it.
    fn from_disk(disk: Self::Disk, settings: &Settings, warnings: &mut Vec<String>) -> Self;
    /// The key file, when one is named.
    fn key_file(&self) -> Option<&Path>;
}

/// The Send fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendFields {
    /// Receiver host name or address.
    pub host: String,
    /// Receiver port; `None` while the typed text is not a port.
    pub port: Option<u16>,
    /// Parallel sessions, 1 to [`MAX_SESSIONS`].
    pub sessions: u8,
    /// Key file.
    pub key_file: Option<PathBuf>,
}

impl Default for SendFields {
    fn default() -> SendFields {
        SendFields {
            host: String::new(),
            port: Some(DEFAULT_PORT),
            sessions: DEFAULT_SESSIONS,
            key_file: None,
        }
    }
}

impl SendFields {
    /// The peer as `qconvoy_core::sender` takes it, `host:port`, an IPv6
    /// address in brackets; `None` without a host or a port.
    pub fn peer(&self) -> Option<String> {
        let port = self.port?;
        let host = self.host.trim();
        if host.is_empty() {
            None
        } else if host.contains(':') && !host.starts_with('[') {
            Some(format!("[{host}]:{port}"))
        } else {
            Some(format!("{host}:{port}"))
        }
    }
}

/// The stored Send fields.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct SendDisk {
    /// Receiver host.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// Receiver port.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// Parallel sessions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sessions: Option<u8>,
    /// Key file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_file: Option<String>,
}

impl Fields for SendFields {
    type Disk = SendDisk;

    fn to_disk(&self, settings: &Settings) -> SendDisk {
        SendDisk {
            host: Some(self.host.clone()).filter(|h| !h.is_empty()),
            port: self.port,
            sessions: Some(self.sessions),
            key_file: self.key_file.as_deref().map(|p| settings.store_path(p)),
        }
    }

    fn from_disk(disk: SendDisk, settings: &Settings, warnings: &mut Vec<String>) -> SendFields {
        let defaults = SendFields::default();
        SendFields {
            host: disk
                .host
                .and_then(|h| host(h, warnings))
                .unwrap_or_default(),
            port: disk.port.filter(|p| *p != 0).or(defaults.port),
            sessions: disk
                .sessions
                .map_or(defaults.sessions, |s| s.clamp(1, MAX_SESSIONS)),
            key_file: path(disk.key_file, settings, "key_file", warnings),
        }
    }

    fn key_file(&self) -> Option<&Path> {
        self.key_file.as_deref()
    }
}

/// The Receive fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceiveFields {
    /// Address to bind; `None` while the typed text is not an IP address.
    pub bind: Option<IpAddr>,
    /// Port; `None` while the typed text is not a port.
    pub port: Option<u16>,
    /// Landing directory.
    pub landing_dir: Option<PathBuf>,
    /// Staging directory; `None` for the default beside the landing directory.
    pub staging_dir: Option<PathBuf>,
    /// Key file.
    pub key_file: Option<PathBuf>,
    /// The allow list as typed: addresses and prefixes separated by commas
    /// or spaces; empty for any address.
    pub allow: String,
}

impl Default for ReceiveFields {
    fn default() -> ReceiveFields {
        ReceiveFields {
            bind: Some(IpAddr::from([0, 0, 0, 0])),
            port: Some(DEFAULT_PORT),
            landing_dir: None,
            staging_dir: None,
            key_file: None,
            allow: String::new(),
        }
    }
}

impl ReceiveFields {
    /// The parsed allow list, or the first entry that does not parse.
    pub fn allow_list(&self) -> Result<AllowList, AllowError> {
        AllowList::parse(&self.allow)
    }

    /// The staging directory the receiver uses when none is chosen:
    /// `<landing>.staging` beside the landing directory.
    pub fn default_staging(&self) -> Option<PathBuf> {
        self.landing_dir
            .as_deref()
            .map(qconvoy_core::receiver::default_staging_dir)
    }
}

/// The stored Receive fields.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct ReceiveDisk {
    /// Address to bind.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bind: Option<String>,
    /// Port.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// Landing directory.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub landing_dir: Option<String>,
    /// Staging directory.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub staging_dir: Option<String>,
    /// Key file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_file: Option<String>,
    /// The allow list as typed. A stored array of texts reads as their list,
    /// and another type as its TOML text, which does not parse as a list.
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "allow_text"
    )]
    pub allow: Option<String>,
    /// The stored settings this build does not know.
    #[serde(flatten, skip_serializing)]
    pub unknown: BTreeMap<String, IgnoredAny>,
}

fn allow_text<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let text = |v: toml::Value| match v {
        toml::Value::String(s) => s,
        other => other.to_string(),
    };
    Ok(Some(match toml::Value::deserialize(d)? {
        toml::Value::Array(list) if !list.is_empty() => {
            list.into_iter().map(text).collect::<Vec<_>>().join(", ")
        }
        other => text(other),
    }))
}

impl Fields for ReceiveFields {
    type Disk = ReceiveDisk;

    fn to_disk(&self, settings: &Settings) -> ReceiveDisk {
        let store = |p: &Option<PathBuf>| p.as_deref().map(|p| settings.store_path(p));
        ReceiveDisk {
            bind: self.bind.map(|a| a.to_string()),
            port: self.port,
            landing_dir: store(&self.landing_dir),
            staging_dir: store(&self.staging_dir),
            key_file: store(&self.key_file),
            allow: Some(self.allow.clone()).filter(|a| !a.trim().is_empty()),
            unknown: BTreeMap::new(),
        }
    }

    fn from_disk(
        disk: ReceiveDisk,
        settings: &Settings,
        warnings: &mut Vec<String>,
    ) -> ReceiveFields {
        let defaults = ReceiveFields::default();
        let bind = match disk.bind {
            None => defaults.bind,
            Some(text) => match text.parse::<IpAddr>() {
                Ok(a) => Some(a),
                Err(_) => {
                    warnings.push(format!(
                        "bind {:?} is not an IP address",
                        escape::escape(text.as_bytes())
                    ));
                    defaults.bind
                }
            },
        };
        // An allow list that does not parse is kept, not dropped: the
        // empty default admits every address. The row shows the error and
        // Receive stays disabled until it is corrected.
        let mut allow = disk.allow.unwrap_or_default();
        // The same for a misspelled `allow`: without a list, the unknown
        // setting takes its place as an entry that does not parse.
        if let Some(name) = disk.unknown.keys().next() {
            let name = escape::escape(name.as_bytes());
            warnings.push(format!("unknown setting {name}"));
            if allow.trim().is_empty() {
                allow = format!("unknown-setting:{name}");
            }
        }
        if let Err(e) = AllowList::parse(&allow) {
            warnings.push(format!("allow {e}"));
        }
        ReceiveFields {
            bind,
            port: disk.port.filter(|p| *p != 0).or(defaults.port),
            landing_dir: path(disk.landing_dir, settings, "landing_dir", warnings),
            staging_dir: path(disk.staging_dir, settings, "staging_dir", warnings),
            key_file: path(disk.key_file, settings, "key_file", warnings),
            allow,
        }
    }

    fn key_file(&self) -> Option<&Path> {
        self.key_file.as_deref()
    }
}

/// A stored host, or `None` with a warning when it is too long or holds
/// whitespace or a control character.
fn host(text: String, warnings: &mut Vec<String>) -> Option<String> {
    let ok = text.len() <= MAX_HOST && !text.chars().any(|c| c.is_whitespace() || c.is_control());
    if ok {
        Some(text)
    } else {
        warnings.push(format!(
            "host {} is not a host name or address",
            escape::escape(text.as_bytes())
        ));
        None
    }
}

/// A stored path resolved for `settings`, or `None` with a warning when it
/// is too long, holds NUL, or is relative and leaves the base.
pub fn path(
    stored: Option<String>,
    settings: &Settings,
    what: &str,
    warnings: &mut Vec<String>,
) -> Option<PathBuf> {
    let text = stored.filter(|t| !t.is_empty())?;
    let p = Path::new(&text);
    let leaves = p.is_relative()
        && p.components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir));
    if text.len() > MAX_PATH_TEXT || text.contains('\0') || leaves {
        warnings.push(format!(
            "{what} {} dropped: not a path under the settings base",
            escape::escape(text.as_bytes())
        ));
        return None;
    }
    Some(settings.resolve_path(p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use qconvoy_core::settings::Mode;

    fn portable(dir: &Path) -> Settings {
        Settings {
            mode: Mode::Portable,
            dir: dir.to_path_buf(),
            install_dir: dir.to_path_buf(),
        }
    }

    #[test]
    fn relative_paths_resolve_against_the_base_and_never_leave_it() {
        let base = std::env::temp_dir().join("qconvoy-fields-base");
        let s = portable(&base);
        let mut w = Vec::new();
        let disk = ReceiveDisk {
            landing_dir: Some("in/box".into()),
            staging_dir: Some("../outside".into()),
            key_file: Some("a\0b".into()),
            bind: Some("not an address".into()),
            port: Some(0),
            ..ReceiveDisk::default()
        };
        let f = ReceiveFields::from_disk(disk, &s, &mut w);
        assert_eq!(f.landing_dir, Some(base.join("in/box")));
        assert_eq!((f.staging_dir, f.key_file), (None, None));
        assert_eq!(f.bind, ReceiveFields::default().bind);
        assert_eq!(f.port, Some(DEFAULT_PORT));
        assert_eq!(w.len(), 3, "{w:?}");
    }

    #[test]
    fn a_stored_allow_list_that_does_not_parse_is_kept_with_a_warning() {
        let s = portable(&std::env::temp_dir().join("qconvoy-fields-allow"));
        let mut w = Vec::new();
        let disk = ReceiveDisk {
            allow: Some("192.0.2.0/24, 192.0.2.300".into()),
            ..ReceiveDisk::default()
        };
        let f = ReceiveFields::from_disk(disk, &s, &mut w);
        assert_eq!(f.allow, "192.0.2.0/24, 192.0.2.300");
        assert_eq!(f.allow_list().unwrap_err().entry, "192.0.2.300");
        assert_eq!(w, ["allow 192.0.2.300: not an IP address or prefix"]);
        let blank = ReceiveFields {
            allow: "  ".into(),
            ..f.clone()
        };
        assert_eq!(blank.to_disk(&s).allow, None);
        assert_eq!(f.to_disk(&s).allow.as_deref(), Some(f.allow.as_str()));
    }

    // Regression: a misspelled or mistyped `allow` left the field empty, which
    // admits every address, with Receive at Startup starting the receiver.
    #[test]
    fn a_stored_list_under_another_name_or_type_never_reads_as_any_address() {
        let dir = crate::testkit::TempDir::new("fields-unknown");
        let s = portable(dir.path());
        let file = dir.path().join("profiles.toml");
        for (stored, allow, parses) in [
            ("alow = \"192.0.2.1\"", "unknown-setting:alow", false),
            ("allow = [\"192.0.2.1\", \"::1\"]", "192.0.2.1, ::1", true),
            ("allow = 5", "5", false),
            ("allow = \" , \"", " , ", false),
            (
                "allow = \"::ffff:192.0.2.0/24\"",
                "::ffff:192.0.2.0/24",
                false,
            ),
            ("mock = 1\nallow = \"192.0.2.1\"", "192.0.2.1", true),
            ("port = 7401", "", true),
        ] {
            let mut w = Vec::new();
            let last: toml::Table = toml::from_str(stored).unwrap();
            let f: ReceiveFields = crate::last::from_table(&last, &s, &mut w);
            assert_eq!((f.allow.as_str(), f.allow_list().is_ok()), (allow, parses));
            let text =
                format!("[[profile]]\nid = \"0123456789abcdef\"\nname = \"mock\"\n{stored}\n");
            std::fs::write(&file, text).unwrap();
            let (p, warnings) = crate::profiles::Profiles::<ReceiveFields>::load(&file, &s);
            assert_eq!(p.list()[0].fields, f, "{warnings:?}");
            assert_eq!(warnings, w);
            // Stored again, it is still not the empty list.
            assert_eq!(f.to_disk(&s).allow.is_none(), allow.is_empty());
        }
    }

    #[test]
    fn the_default_staging_directory_sits_beside_the_landing_directory() {
        let mut f = ReceiveFields::default();
        assert_eq!(f.default_staging(), None);
        f.landing_dir = Some(PathBuf::from("in"));
        assert_eq!(f.default_staging(), Some(PathBuf::from("in.staging")));
    }

    #[test]
    fn send_fields_round_trip_and_clamp() {
        let base = std::env::temp_dir().join("qconvoy-fields-send");
        let s = portable(&base);
        let f = SendFields {
            host: "receiver.example.test".into(),
            port: Some(7400),
            sessions: 3,
            key_file: Some(base.join("peer.key")),
        };
        let disk = f.to_disk(&s);
        assert_eq!(disk.key_file.as_deref(), Some("peer.key"));
        let mut w = Vec::new();
        assert_eq!(SendFields::from_disk(disk, &s, &mut w), f);
        let wide = SendDisk {
            sessions: Some(9),
            host: Some("bad host".into()),
            ..SendDisk::default()
        };
        let g = SendFields::from_disk(wide, &s, &mut w);
        assert_eq!((g.sessions, g.host.as_str()), (MAX_SESSIONS, ""));
        assert_eq!(w.len(), 1);
        assert_eq!(f.peer().as_deref(), Some("receiver.example.test:7400"));
        let v6 = SendFields {
            host: "::1".into(),
            ..f
        };
        assert_eq!(v6.peer().as_deref(), Some("[::1]:7400"));
    }
}
