//! Release versions: `MAJOR.MINOR.PATCH` with an optional `-rcN`.

use std::cmp::Ordering;
use std::fmt;

/// The longest version or tag text parsed, in bytes.
pub const MAX_TEXT: usize = 64;

/// A release version. A release candidate orders below its final release.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Version {
    /// Major.
    pub major: u32,
    /// Minor.
    pub minor: u32,
    /// Patch.
    pub patch: u32,
    /// The release-candidate number; `None` for a final release.
    pub rc: Option<u32>,
}

impl Version {
    /// Parses `0.1.0`, `v0.1.0`, `0.1.0-rc1` or either with `+build`
    /// metadata of ASCII letters, digits, `.` and `-`, which is ignored. Any
    /// other form, `continuous` included, is `None`, and so is text over
    /// [`MAX_TEXT`] bytes, so a parsed tag is safe in a URL path.
    pub fn parse(text: &str) -> Option<Version> {
        if text.len() > MAX_TEXT {
            return None;
        }
        let text = text.strip_prefix('v').unwrap_or(text);
        let text = match text.split_once('+') {
            Some((v, build)) => {
                let ok = |b: u8| b.is_ascii_alphanumeric() || b == b'.' || b == b'-';
                (!build.is_empty() && build.bytes().all(ok)).then_some(v)?
            }
            None => text,
        };
        let (core, rc) = match text.split_once('-') {
            Some((core, pre)) => (core, Some(number(pre.strip_prefix("rc")?)?)),
            None => (text, None),
        };
        let mut parts = core.split('.');
        let major = number(parts.next()?)?;
        let minor = number(parts.next()?)?;
        let patch = number(parts.next()?)?;
        parts.next().is_none().then_some(Version {
            major,
            minor,
            patch,
            rc,
        })
    }

    /// True for a final release.
    pub fn is_final(&self) -> bool {
        self.rc.is_none()
    }
}

fn number(text: &str) -> Option<u32> {
    (!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

impl Ord for Version {
    fn cmp(&self, other: &Version) -> Ordering {
        let rc = |v: &Version| v.rc.map_or((1, 0), |n| (0, n));
        (self.major, self.minor, self.patch, rc(self)).cmp(&(
            other.major,
            other.minor,
            other.patch,
            rc(other),
        ))
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Version) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        match self.rc {
            Some(n) => write!(f, "-rc{n}"),
            None => Ok(()),
        }
    }
}

/// This build's version: `QCONVOY_VERSION` at build time (CI sets it from a
/// `v*` tag), else the crate version.
pub fn current() -> Option<Version> {
    Version::parse(option_env!("QCONVOY_VERSION").unwrap_or(env!("CARGO_PKG_VERSION")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_parse_and_order_with_candidates_below_their_final() {
        let v = |t| Version::parse(t).unwrap();
        assert_eq!(v("v0.1.0").to_string(), "0.1.0");
        assert_eq!(v("0.1.0-rc2+abc1234").to_string(), "0.1.0-rc2");
        assert!(v("0.1.0-rc1") < v("0.1.0-rc2"));
        assert!(v("0.1.0-rc10") > v("0.1.0-rc9"));
        assert!(v("0.1.0-rc2") < v("0.1.0"));
        assert!(v("0.1.0") < v("0.1.1-rc1"));
        assert!(v("0.9.0") < v("0.10.0"));
        assert!(v("0.1.0").is_final() && !v("0.1.0-rc1").is_final());
        for bad in [
            "continuous",
            "",
            "v",
            "1.2",
            "1.2.3.4",
            "1.2.x",
            "1.2.3-beta1",
            "1.2.3-rc",
            "-1.2.3",
            "1.2.+3",
            "1.2.3+",
            "1.2.3+a/../b",
            "1.2.3+a+b",
            "99999999999.0.0",
            &"1".repeat(MAX_TEXT + 1),
        ] {
            assert_eq!(Version::parse(bad), None, "{bad}");
        }
        assert!(current().is_some());
    }
}
