//! Path checks the service installers share, as text so every platform tests
//! them.

#[cfg(any(windows, target_os = "linux"))]
use std::fs;
#[cfg(any(windows, target_os = "linux"))]
use std::io;
use std::path::{Path, PathBuf};

use super::names::STAGING_END;

/// `<landing>.staging` beside `landing`, the receiver's default staging
/// directory.
pub fn beside(landing: &Path) -> PathBuf {
    let mut name = landing.file_name().unwrap_or_default().to_os_string();
    name.push(STAGING_END);
    landing.with_file_name(name)
}

#[cfg(any(windows, target_os = "linux"))]
/// `path` with the links and the spelling of its longest existing part
/// resolved.
pub fn resolved(path: &Path) -> io::Result<PathBuf> {
    for there in path.ancestors() {
        match fs::canonicalize(there) {
            Ok(real) => {
                let rest = path.strip_prefix(there).map_err(io::Error::other)?;
                // A join with an empty path adds a separator.
                return Ok(real.components().chain(rest.components()).collect());
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::NotFound.into())
}

#[cfg(any(windows, target_os = "linux"))]
/// True when the folder `dir` is one of `used` or above one, also by another
/// name, and when that cannot be read.
pub fn in_use(dir: &Path, used: Option<&[PathBuf]>) -> bool {
    let Some(used) = used else {
        return true;
    };
    let Ok(dir) = resolved(dir) else {
        return !used.is_empty();
    };
    used.iter()
        .any(|used| resolved(used).map_or(true, |used| used.starts_with(&dir)))
}

/// True when the Windows path `path` names an entry strictly inside the
/// folder `root`, compared without ASCII case. A `\\?\` prefix on either is
/// ignored; `root` itself and a sibling such as `Program Files2` are not
/// inside. `path` must be canonical: a `..` component makes it false.
pub fn is_under(root: &str, path: &str) -> bool {
    let strip = |p: &str| -> String {
        p.strip_prefix(r"\\?\")
            .unwrap_or(p)
            .trim_end_matches('\\')
            .to_ascii_lowercase()
    };
    let root = strip(root);
    let path = strip(path);
    if root.is_empty() || path.split('\\').any(|c| c == "..") {
        return false;
    }
    path.strip_prefix(&root)
        .is_some_and(|rest| rest.len() > 1 && rest.starts_with('\\'))
}

/// True when `path` can go into a systemd unit file as one word: absolute,
/// UTF-8, and free of whitespace, control characters, quotes, `\`, `%`
/// (a specifier) and `$` (a variable in `Exec` lines).
pub fn unit_path_ok(path: &Path) -> bool {
    let Some(text) = path.to_str() else {
        return false;
    };
    text.starts_with('/')
        && !text
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || "\"'\\%$".contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn under_program_files_is_strict_and_case_blind() {
        let pf = r"C:\Program Files";
        assert!(is_under(pf, r"C:\Program Files\QConvoy\qconvoy.exe"));
        assert!(is_under(pf, r"\\?\c:\program files\QConvoy\qconvoy.exe"));
        assert!(is_under(r"C:\Program Files\", r"C:\Program Files\q.exe"));
        for path in [
            r"C:\Program Files",
            r"C:\Program Files\",
            r"C:\Program Files2\QConvoy\qconvoy.exe",
            r"C:\Users\a\AppData\Local\Programs\QConvoy\qconvoy.exe",
            r"C:\Program Files\..\Temp\qconvoy.exe",
        ] {
            assert!(!is_under(pf, path), "{path}");
        }
        assert!(!is_under("", r"C:\q.exe"));
    }

    #[test]
    fn unit_paths_are_one_plain_word() {
        assert!(unit_path_ok(Path::new("/srv/qconvoy/in")));
        for bad in [
            "srv/in",
            "/srv/in box",
            "/srv/%h",
            "/srv/a\"b",
            "/srv/$X",
            "/srv/a\\b",
        ] {
            assert!(!unit_path_ok(Path::new(bad)), "{bad}");
        }
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn a_folder_is_in_use_by_any_name_and_when_a_used_one_is_below_it() {
        let dir = std::env::temp_dir().join(format!("qconvoy-in-use-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("a/b")).unwrap();
        fs::create_dir(dir.join("c")).unwrap();
        let used = [dir.join("a/b"), dir.join("a/missing")];
        for (name, expected) in [
            ("a", true),
            ("a/b", true),
            ("a/../a/b", true),
            ("a/missing", true),
            ("a/b/c", false),
            ("c", false),
        ] {
            assert_eq!(in_use(&dir.join(name), Some(&used)), expected, "{name}");
        }
        assert!(!in_use(&dir.join("a"), Some(&[])));
        assert!(in_use(&dir.join("c"), None));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.join("a"), dir.join("link")).unwrap();
            assert!(in_use(&dir.join("a/b"), Some(&[dir.join("link/b")])));
            assert!(in_use(&dir.join("link/b"), Some(&used)));
        }
        #[cfg(windows)]
        assert!(in_use(&dir.join("A").join("B"), Some(&used)));
        fs::remove_dir_all(&dir).unwrap();
    }
}
