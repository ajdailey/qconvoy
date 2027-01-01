//! What the service commands read from the service's folder, and only when
//! [`Host`] accepts the file.

use std::io;
use std::path::{Path, PathBuf};

use qconvoy_core::config::{self, Config};
use qconvoy_core::receiver::default_staging_dir;
use qconvoy_core::settings::CONFIG_FILE;
use qconvoy_sys::service::{Host, Paths};

/// The settings in the service's folder, the defaults without a file. An error
/// for a file that a receiver or [`Host`] refuses.
pub(super) fn settings(host: &dyn Host, paths: &Paths) -> Result<Config, String> {
    let file = host.local(&paths.settings_dir.join(CONFIG_FILE));
    check_settings(host, &file)?;
    config::load_for_receiver(&file)
}

/// Refuses the `qconvoy.toml` `file` that [`Host`] refuses, with what to do.
pub(super) fn check_settings(host: &dyn Host, file: &Path) -> Result<(), String> {
    let action = "check what it holds, then let only Administrators own and change it";
    host.check_file(file).map_err(|e| format!("{e}; {action}"))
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
