//! What the service commands read from the service's folder, from the open file
//! that [`Host`] accepted.

use std::io;
use std::path::PathBuf;

use qconvoy_core::config::{self, Config, MAX_CONFIG};
use qconvoy_core::durable::read_open_capped;
use qconvoy_core::receiver::default_staging_dir;
use qconvoy_core::settings::CONFIG_FILE;
use qconvoy_sys::service::{Host, Paths};

/// The settings in the service's folder, the defaults without a file. An error
/// for a file that a receiver or [`Host`] refuses.
pub(super) fn settings(host: &dyn Host, paths: &Paths) -> Result<Config, String> {
    Ok(read(host, paths)?
        .map(|(_, config)| config)
        .unwrap_or_default())
}

/// The bytes of the `qconvoy.toml` in the service's folder and the settings in
/// them; `None` without a file. Errors as [`settings`].
pub(super) fn read(host: &dyn Host, paths: &Paths) -> Result<Option<(Vec<u8>, Config)>, String> {
    let shown = host.local(&paths.settings_dir.join(CONFIG_FILE));
    let action = "check what it holds, then let only Administrators own and change it";
    let file = host.open_file(&shown).map_err(|e| match e.kind() {
        io::ErrorKind::PermissionDenied => format!("{e}; {action}"),
        _ => e.to_string(),
    })?;
    let Some(file) = file else {
        return Ok(None);
    };
    let mut bytes = Vec::new();
    read_open_capped(&file, MAX_CONFIG, &mut bytes)
        .map_err(|e| format!("cannot read {}: {e}", shown.display()))?;
    let config = config::parse_for_receiver(&shown, &bytes)?;
    Ok(Some((bytes, config)))
}

/// [`Change::finish`](qconvoy_sys::service::Change::finish) with the folders of
/// the installed service.
pub(super) fn finish(host: &dyn Host, paths: &Paths) -> io::Result<()> {
    let used = if host.installed()? {
        used(host, paths)
    } else {
        Some(Vec::new())
    };
    host.finish(used.as_deref())
}

/// The folders that the settings name; `None` when they cannot be read.
fn used(host: &dyn Host, paths: &Paths) -> Option<Vec<PathBuf>> {
    let config = settings(host, paths).ok()?;
    let landing = paths.settings_dir.join(config.receive.landing_dir?);
    let staging = match config.receive.staging_dir {
        Some(dir) => paths.settings_dir.join(dir),
        None => default_staging_dir(&landing),
    };
    Some(vec![host.local(&landing), host.local(&staging)])
}
