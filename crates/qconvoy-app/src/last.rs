//! The last-used connection fields of a program: the `[last]` table of its
//! settings file, written at close and restored at launch in place of the
//! selected profile's fields.
//!
//! Each value is read alone, so a value of the wrong type takes its default
//! with one warning and leaves the other values and settings as read; the
//! [`Fields`] checks then apply as they do to a profile. The key file is
//! stored as a path, never its contents.

use qconvoy_core::escape;
use qconvoy_core::settings::Settings;
use toml::Table;

use crate::fields::Fields;

/// `fields` as the `[last]` table, paths written for `settings`.
pub fn to_table<F: Fields>(fields: &F, settings: &Settings) -> Result<Table, String> {
    Table::try_from(fields.to_disk(settings)).map_err(|e| format!("last-used fields: {e}"))
}

/// The fields stored in `table`; a value that fails to read or to check is
/// replaced by its default with a warning.
pub fn from_table<F: Fields>(table: &Table, settings: &Settings, warnings: &mut Vec<String>) -> F {
    let mut kept = Table::new();
    for (name, value) in table {
        let alone = Table::from_iter([(name.clone(), value.clone())]);
        if alone.try_into::<F::Disk>().is_ok() {
            kept.insert(name.clone(), value.clone());
        } else {
            warnings.push(format!(
                "last-used {} dropped: not a valid value",
                escape::escape(name.as_bytes())
            ));
        }
    }
    let disk = kept.try_into::<F::Disk>().unwrap_or_default();
    F::from_disk(disk, settings, warnings)
}

#[cfg(test)]
mod tests {
    use std::net::IpAddr;
    use std::path::Path;

    use qconvoy_core::settings::Mode;

    use super::*;
    use crate::fields::{DEFAULT_PORT, DEFAULT_SESSIONS, ReceiveFields, SendFields};

    fn portable(dir: &Path) -> Settings {
        Settings {
            mode: Mode::Portable,
            dir: dir.to_path_buf(),
            install_dir: dir.to_path_buf(),
        }
    }

    #[test]
    fn fields_round_trip_with_paths_relative_to_a_portable_base() {
        let base = std::env::temp_dir().join("qconvoy-last");
        let s = portable(&base);
        let send = SendFields {
            host: "receiver.example.test".into(),
            port: Some(7400),
            sessions: 3,
            key_file: Some(base.join("keys/peer.key")),
        };
        let t = to_table(&send, &s).unwrap();
        assert_eq!(
            t.get("key_file").and_then(|v| v.as_str()),
            Some("keys/peer.key")
        );
        let mut w = Vec::new();
        assert_eq!(from_table::<SendFields>(&t, &s, &mut w), send);
        let receive = ReceiveFields {
            bind: Some(IpAddr::from([192, 168, 1, 5])),
            port: Some(7401),
            landing_dir: Some(base.join("in")),
            staging_dir: Some(base.join("stage")),
            key_file: Some(base.join("peer.key")),
            allow: "192.0.2.0/24, 2001:db8::1".into(),
        };
        let t = to_table(&receive, &s).unwrap();
        assert_eq!(from_table::<ReceiveFields>(&t, &s, &mut w), receive);
        assert!(w.is_empty(), "{w:?}");
    }

    #[test]
    fn a_missing_or_malformed_value_takes_its_default() {
        let s = portable(&std::env::temp_dir().join("qconvoy-last"));
        let t: Table = toml::from_str(
            "host = \"receiver.example.test\"\nport = \"seven\"\nsessions = 300\n\
             key_file = 5\nextra = true\n",
        )
        .unwrap();
        let mut w = Vec::new();
        let f = from_table::<SendFields>(&t, &s, &mut w);
        assert_eq!(f.host, "receiver.example.test");
        assert_eq!(f.port, Some(DEFAULT_PORT));
        assert_eq!(f.sessions, DEFAULT_SESSIONS);
        assert_eq!(f.key_file, None);
        assert_eq!(w.len(), 3, "{w:?}");
        let mut w = Vec::new();
        let empty = from_table::<ReceiveFields>(&Table::new(), &s, &mut w);
        assert_eq!(empty, ReceiveFields::default());
        assert!(w.is_empty());
    }
}
