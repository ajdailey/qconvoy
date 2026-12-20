//! The update check of the GUI programs: Help > Check for Updates and the
//! check at startup, OFF by default.
//!
//! [`check`] reads one GitHub releases API endpoint per channel through a
//! [`Fetch`], at most [`MAX_RESPONSE`] bytes, and returns a newer release or
//! `None`. Nothing is downloaded or installed: a newer release is shown with
//! its notes and its release page, and a package-managed install is told to
//! update through its package manager. The CLI makes no update call; its
//! dependency tree holds no HTTP client (`scripts/check-mvc.sh`).

use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use crate::prefs::Channel;

pub mod http;
pub mod release;
pub mod version;

pub use release::Release;
pub use version::Version;

/// The Stable channel's endpoint: the latest final release.
pub const STABLE_URL: &str = "https://api.github.com/repos/ajdailey/qconvoy/releases/latest";
/// The Testing channel's endpoint: the 10 newest releases, pre-releases
/// included.
pub const TESTING_URL: &str = "https://api.github.com/repos/ajdailey/qconvoy/releases?per_page=10";
/// The largest response read, in bytes.
pub const MAX_RESPONSE: u64 = 1024 * 1024;
/// The most characters of an error a failed check logs or shows.
const LOG_EXCERPT: usize = 200;

/// The endpoint `channel` reads.
pub fn url(channel: Channel) -> &'static str {
    match channel {
        Channel::Stable => STABLE_URL,
        Channel::Testing => TESTING_URL,
    }
}

/// The log text of a failed check of `channel`: the channel, the endpoint's
/// path and the error, its first [`LOG_EXCERPT`] characters escaped.
pub fn failure_log(channel: Channel, error: &str) -> String {
    let url = url(channel);
    let path = url
        .split_once("://")
        .and_then(|(_, rest)| rest.find('/').and_then(|i| rest.get(i..)))
        .unwrap_or(url);
    let name = match channel {
        Channel::Stable => "stable",
        Channel::Testing => "testing",
    };
    format!(
        "update check failed: channel {name}, GET {path}: {}",
        excerpt(error)
    )
}

/// `error` as a log line or the dialog shows it: its first [`LOG_EXCERPT`]
/// characters escaped, then `...` when cut.
pub fn excerpt(error: &str) -> String {
    let cut: String = error.chars().take(LOG_EXCERPT).collect();
    let more = if cut.len() < error.len() { "..." } else { "" };
    format!("{}{more}", qconvoy_core::escape::escape(cut.as_bytes()))
}

/// An HTTPS GET. Runs on a worker; tests supply a fake.
pub trait Fetch: Send + Sync {
    /// The body of `url`, failing past `limit` bytes.
    fn get(&self, url: &str, limit: u64) -> Result<Vec<u8>, String>;
}

/// The real client for this build's version.
pub fn https() -> Arc<dyn Fetch> {
    let version = version::current().map_or_else(|| "unknown".to_string(), |v| v.to_string());
    Arc::new(http::HttpsFetch::new(&version))
}

/// The package manager that installed this copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Manager {
    /// apt.
    Apt,
    /// yum or dnf.
    Yum,
}

/// How this copy was installed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Install {
    /// A download, an installer or a portable folder.
    #[default]
    Standalone,
    /// A package manager.
    Managed(Manager),
}

/// The package marker: a file beside the binaries that the .deb and the
/// .rpm install, one line naming the package manager (`apt` or `yum`).
pub const PACKAGE_MARKER: &str = "package.txt";
/// The most of the marker read, in bytes.
const MARKER_LIMIT: u64 = 64;

/// How the copy in `install_dir` was installed, from its package marker;
/// `Standalone` when the marker is absent, not a regular file, unreadable or
/// names no known manager. Blocks; runs on a worker.
pub fn installed(install_dir: &Path) -> Install {
    let path = install_dir.join(PACKAGE_MARKER);
    // A FIFO or device in its place would block the open or the read.
    if !path.is_file() {
        return Install::Standalone;
    }
    let mut text = String::new();
    let read = File::open(&path).and_then(|f| f.take(MARKER_LIMIT).read_to_string(&mut text));
    match (read, text.trim()) {
        (Ok(_), "apt") => Install::Managed(Manager::Apt),
        (Ok(_), "yum") => Install::Managed(Manager::Yum),
        _ => Install::Standalone,
    }
}

/// What a check found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// A newer release.
    Newer(Release),
    /// This build is the newest `channel` offers.
    Current(Version),
}

/// Checks `channel` for a release newer than `current`. Blocks; runs on a
/// worker.
pub fn check(
    fetch: &dyn Fetch,
    channel: Channel,
    current: Option<Version>,
) -> Result<Found, String> {
    let current = current.ok_or("this build's version is not a release version")?;
    let body = fetch.get(url(channel), MAX_RESPONSE)?;
    Ok(match release::newest(&body, channel)? {
        Some(r) if r.version > current => Found::Newer(r),
        _ => Found::Current(current),
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    struct Fake {
        body: Result<Vec<u8>, String>,
        asked: Mutex<Vec<(String, u64)>>,
    }

    impl Fetch for Fake {
        fn get(&self, url: &str, limit: u64) -> Result<Vec<u8>, String> {
            self.asked.lock().unwrap().push((url.to_string(), limit));
            self.body.clone()
        }
    }

    fn fake(body: &str) -> Fake {
        Fake {
            body: Ok(body.as_bytes().to_vec()),
            asked: Mutex::new(Vec::new()),
        }
    }

    #[test]
    fn the_package_marker_names_the_manager() {
        let dir = crate::testkit::TempDir::new("marker");
        assert_eq!(installed(dir.path()), Install::Standalone);
        let marker = dir.path().join(PACKAGE_MARKER);
        for (text, install) in [
            ("apt\n", Install::Managed(Manager::Apt)),
            ("yum", Install::Managed(Manager::Yum)),
            ("apt\r\n", Install::Managed(Manager::Apt)),
            ("brew\n", Install::Standalone),
            ("", Install::Standalone),
        ] {
            std::fs::write(&marker, text).unwrap();
            assert_eq!(installed(dir.path()), install, "{text:?}");
        }
        // Only the first 64 bytes are read.
        std::fs::write(&marker, format!("apt{}", " ".repeat(100))).unwrap();
        assert_eq!(installed(dir.path()), Install::Managed(Manager::Apt));
        std::fs::write(&marker, format!("{}apt", " ".repeat(100))).unwrap();
        assert_eq!(installed(dir.path()), Install::Standalone);
        std::fs::remove_file(&marker).unwrap();
        std::fs::create_dir(&marker).unwrap();
        assert_eq!(installed(dir.path()), Install::Standalone);
    }

    #[test]
    fn a_newer_release_is_found_on_the_channel_endpoint() {
        let v = |t| Version::parse(t);
        let f = fake(r#"{"tag_name": "v0.2.0", "body": "notes"}"#);
        let found = check(&f, Channel::Stable, v("0.1.0")).unwrap();
        assert!(matches!(found, Found::Newer(r) if r.version == v("0.2.0").unwrap()));
        assert_eq!(
            *f.asked.lock().unwrap(),
            vec![(STABLE_URL.to_string(), MAX_RESPONSE)]
        );
        assert_eq!(
            check(&f, Channel::Stable, v("0.2.0")),
            Ok(Found::Current(v("0.2.0").unwrap()))
        );
        let f = fake(r#"[{"tag_name": "v0.2.0-rc1", "prerelease": true}]"#);
        let found = check(&f, Channel::Testing, v("0.1.0")).unwrap();
        assert!(matches!(found, Found::Newer(_)));
        assert_eq!(f.asked.lock().unwrap()[0].0, TESTING_URL);
        // A release candidate is newer than the candidate before it.
        assert!(matches!(
            check(&f, Channel::Testing, v("0.2.0-rc0")),
            Ok(Found::Newer(_))
        ));
    }

    #[test]
    fn a_dev_build_is_older_than_its_candidates_and_newer_than_the_last_release() {
        let dev = Version::parse("0.1.1-dev");
        let stable = |tag: &str| fake(&format!(r#"{{"tag_name": "{tag}"}}"#));
        assert_eq!(
            check(&stable("v0.1.0"), Channel::Stable, dev),
            Ok(Found::Current(dev.unwrap()))
        );
        assert!(matches!(
            check(&stable("v0.1.1"), Channel::Stable, dev),
            Ok(Found::Newer(r)) if r.version == Version::parse("0.1.1").unwrap()
        ));
        let testing =
            fake(r#"[{"tag_name": "v0.1.1-rc1", "prerelease": true}, {"tag_name": "v0.1.0"}]"#);
        assert!(matches!(
            check(&testing, Channel::Testing, dev),
            Ok(Found::Newer(r)) if r.version == Version::parse("0.1.1-rc1").unwrap()
        ));
        // Stable skips the candidate, leaving 0.1.0.
        assert_eq!(
            check(&testing, Channel::Stable, dev),
            Ok(Found::Current(dev.unwrap()))
        );
    }

    #[test]
    fn a_fetch_error_or_an_unknown_build_version_is_an_error() {
        let f = Fake {
            body: Err("timed out".into()),
            asked: Mutex::new(Vec::new()),
        };
        assert_eq!(
            check(&f, Channel::Stable, Version::parse("0.1.0")),
            Err("timed out".into())
        );
        assert!(check(&fake("{}"), Channel::Stable, None).is_err());
    }

    #[test]
    fn a_failure_logs_the_channel_path_and_an_escaped_excerpt() {
        assert_eq!(
            failure_log(Channel::Stable, "http status: 404"),
            "update check failed: channel stable, GET /repos/ajdailey/qconvoy/releases/latest: \
             http status: 404"
        );
        let long = format!("bad\u{1b}[2J{}", "x".repeat(500));
        let line = failure_log(Channel::Testing, &long);
        assert!(line.contains("GET /repos/ajdailey/qconvoy/releases?per_page=10: bad\\u{1b}[2J"));
        assert!(line.ends_with("x..."), "{line}");
        assert!(line.len() < 320, "{}", line.len());
        assert_eq!(excerpt("short"), "short");
        assert!(line.ends_with(&format!(": {}", excerpt(&long))), "{line}");
    }
}
