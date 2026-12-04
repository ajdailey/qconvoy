//! Path checks the service installers share, as text so every platform tests
//! them.

use std::path::{Path, PathBuf};

/// `<landing>.staging` beside `landing`, the receiver's default staging
/// directory.
pub fn beside(landing: &Path) -> PathBuf {
    let mut name = landing.file_name().unwrap_or_default().to_os_string();
    name.push(".staging");
    landing.with_file_name(name)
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
}
