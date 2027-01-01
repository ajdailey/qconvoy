//! The names of the service's own files and folders in its settings folder. Code
//! that creates one there takes its name from here; on Windows a landing folder
//! cannot have one.
//!
//! A name derived from one of these must be that name with a `.` and more
//! appended, as `.new`, `.1`, `.invalid` and `.staging` are.

/// The configuration file.
#[cfg(any(windows, target_os = "linux", test))]
pub const CONFIG: &str = "qconvoy.toml";
/// [`Paths::key_file`](super::Paths::key_file).
#[cfg(any(windows, target_os = "linux", test))]
pub const RECEIVE_KEY: &str = "receive.key";
/// [`Paths::export_file`](super::Paths::export_file).
#[cfg(any(windows, target_os = "linux", test))]
pub const SENDER_KEY: &str = "sender.key";
/// [`Paths::log_file`](super::Paths::log_file).
#[cfg(any(windows, test))]
pub const LOG: &str = "qconvoy.log";
/// [`Paths::saved_dir`](super::Paths::saved_dir).
#[cfg(any(windows, target_os = "linux", test))]
pub const SAVED: &str = "service-change";
/// [`Paths::default_landing`](super::Paths::default_landing).
#[cfg(any(windows, test))]
pub const LANDING: &str = "landing";
/// What the name of a staging folder has after the landing folder's.
pub const STAGING_END: &str = ".staging";
/// The start and the end of the name of the file that keeps the settings folder in
/// place while a command runs.
#[cfg(any(windows, test))]
pub const PIN: (&str, &str) = ("command-", ".tmp");

/// The files that only an administrator's command writes.
#[cfg(any(windows, test))]
pub const ADMIN_FILES: [&str; 3] = [CONFIG, RECEIVE_KEY, SENDER_KEY];

/// `name` as Windows compares names: without case, and without the dots and spaces
/// at the end, which Windows drops.
#[cfg(any(windows, test))]
fn compared(name: &str) -> String {
    name.trim_end_matches(['.', ' ']).to_lowercase()
}

/// True for the name of a staging folder.
#[cfg(any(windows, test))]
pub fn is_staging(name: &str) -> bool {
    compared(name).ends_with(STAGING_END)
}

/// True when `name` is one of the service's own, or derived from one.
#[cfg(any(windows, test))]
pub fn is_own(name: &str) -> bool {
    let name = compared(name);
    let own = ADMIN_FILES.iter().chain(&[LOG, SAVED, LANDING]);
    own.filter_map(|own| name.strip_prefix(own))
        .any(|rest| rest.is_empty() || rest.starts_with('.'))
        || (name.starts_with(PIN.0) && name.ends_with(PIN.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_of_the_service_and_the_ones_derived_from_them_are_known_in_any_case() {
        for own in [
            "qconvoy.toml",
            "QCONVOY.TOML",
            "qconvoy.toml.new",
            "qconvoy.toml.invalid",
            "receive.key",
            "Receive.Key. .",
            "sender.key",
            "qconvoy.log",
            "qconvoy.log.1",
            "service-change",
            "Service-Change.",
            "landing",
            "landing.staging",
            "landing.staging.staging",
            "command-12-34-0.tmp",
        ] {
            assert!(is_own(own), "{own}");
        }
        for other in [
            "",
            "in",
            "qconvoy",
            "qconvoy.tom",
            "my receive.key",
            "landing2",
            "landing folder",
            "service-changes",
            "command-center",
            "in.staging",
        ] {
            assert!(!is_own(other), "{other}");
        }
        for (name, staging) in [
            ("in.staging", true),
            ("In.Staging. ", true),
            ("in", false),
            ("staging", false),
            ("in.staging.old", false),
        ] {
            assert_eq!(is_staging(name), staging, "{name}");
        }
    }
}
