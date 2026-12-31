//! The landing and staging directory checks and the `systemctl show`
//! parser of the systemd host.

use std::io;
use std::path::{Component, Path};

use super::STATE;
use crate::service::{State, unit_path_ok};

/// Refuses a landing or staging directory the unit cannot name or reach,
/// and a staging directory outside the landing directory's mount: inside
/// [`STATE`] with the landing directory, or inside the landing directory.
pub(super) fn check_dirs(landing: &Path, staging: &Path) -> io::Result<()> {
    for dir in [landing, staging] {
        if !unit_path_ok(dir)
            || dir
                .components()
                .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
            || [Path::new("/home"), Path::new("/root")]
                .iter()
                .any(|h| dir.starts_with(h))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "{}: the service needs an absolute directory outside /home and /root, without . or .. components, spaces, quotes, \\, % or $",
                    dir.display()
                ),
            ));
        }
    }
    let together = if landing.starts_with(STATE) {
        staging.starts_with(STATE)
    } else {
        staging.starts_with(landing) && staging != landing
    };
    if !together {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "staging {} must be inside landing {} or both inside {STATE}: systemd mounts each writable directory separately, and a rename between two fails",
                staging.display(),
                landing.display()
            ),
        ));
    }
    Ok(())
}

/// The [`State`] in `systemctl show` output.
pub(super) fn parse_show(text: &str) -> State {
    let value = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
            .unwrap_or("")
    };
    let (active, sub) = (value("ActiveState"), value("SubState"));
    State {
        running: active == "active" && sub == "running",
        // A failed unit waits in `activating (auto-restart)` for its restart.
        active: ["active", "activating", "reloading"].contains(&active),
        pid: value("MainPID").parse().unwrap_or(0),
        text: format!("{active} ({sub}), result {}", value("Result")),
    }
}
