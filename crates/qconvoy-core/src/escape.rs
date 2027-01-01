//! Escaping of peer-supplied text before it reaches a log or a screen.

use std::path::{Component, MAIN_SEPARATOR, Path};

/// `bytes` as printable text: invalid UTF-8 as `\xNN`, control and format
/// characters and the Unicode line and paragraph separators as `\u{N}`,
/// backslash doubled.
pub fn escape(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    push_escaped(&mut out, bytes, true);
    out
}

fn push_escaped(out: &mut String, bytes: &[u8], double_backslash: bool) {
    for chunk in bytes.utf8_chunks() {
        for c in chunk.valid().chars() {
            match c {
                '\\' if double_backslash => out.push_str("\\\\"),
                c if c.is_control() || is_unprintable(c) => {
                    out.push_str(&format!("\\u{{{:x}}}", u32::from(c)));
                }
                c => out.push(c),
            }
        }
        for b in chunk.invalid() {
            out.push_str(&format!("\\x{b:02x}"));
        }
    }
}

/// `path` escaped component by component, for a path that names a file
/// another user may have created. Separators and a Windows prefix print as
/// one backslash on Windows; a backslash inside a Unix file name is doubled,
/// as [`escape`] doubles it.
pub fn path(path: &Path) -> String {
    let mut out = String::new();
    let mut after_name = false;
    for part in path.components() {
        match part {
            Component::Prefix(p) => push_escaped(&mut out, p.as_os_str().as_encoded_bytes(), false),
            Component::RootDir => out.push(MAIN_SEPARATOR),
            other => {
                if after_name {
                    out.push(MAIN_SEPARATOR);
                }
                push_escaped(&mut out, other.as_os_str().as_encoded_bytes(), true);
            }
        }
        after_name = matches!(
            part,
            Component::Normal(_) | Component::CurDir | Component::ParentDir
        );
    }
    out
}

fn is_unprintable(c: char) -> bool {
    use unicode_general_category::GeneralCategory::{Format, LineSeparator, ParagraphSeparator};
    matches!(
        unicode_general_category::get_general_category(c),
        Format | LineSeparator | ParagraphSeparator
    )
}

#[cfg(test)]
mod tests {
    use super::{MAIN_SEPARATOR, Path, escape, path};

    #[test]
    fn control_format_separator_and_invalid_bytes_are_escaped() {
        assert_eq!(escape(b"a\nb"), "a\\u{a}b");
        assert_eq!(escape("x\u{202e}y".as_bytes()), "x\\u{202e}y");
        assert_eq!(
            escape("a\u{2028}b\u{2029}".as_bytes()),
            "a\\u{2028}b\\u{2029}"
        );
        assert_eq!(escape(b"\xff\\"), "\\xff\\\\");
        assert_eq!(escape("caf\u{e9}".as_bytes()), "caf\u{e9}");
    }

    #[test]
    fn a_separator_prints_as_one_character() {
        let joined = Path::new("dir").join("a\nb");
        assert_eq!(path(&joined), format!("dir{MAIN_SEPARATOR}a\\u{{a}}b"));
        assert_eq!(
            path(Path::new("/x/./y/")),
            format!("{0}x{0}y", MAIN_SEPARATOR)
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_windows_path_keeps_single_backslashes() {
        assert_eq!(path(Path::new(r"C:\Users\a.txt")), r"C:\Users\a.txt");
        assert_eq!(path(Path::new(r"\\?\C:\a")), r"\\?\C:\a");
        assert_eq!(path(Path::new(r"\\host\share\a")), r"\\host\share\a");
    }

    #[cfg(unix)]
    #[test]
    fn a_backslash_in_a_unix_name_is_doubled() {
        assert_eq!(path(Path::new("/d/a\\b")), "/d/a\\\\b");
    }
}
