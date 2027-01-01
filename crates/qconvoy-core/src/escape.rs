//! Escaping of peer-supplied text before it reaches a log or a screen.

use std::path::{Component, MAIN_SEPARATOR, Path};

mod emoji;

/// `bytes` as printable text: invalid UTF-8 as `\xNN`, control and format
/// characters, the Unicode line and paragraph separators and the characters
/// that print as nothing or a blank as `\u{N}`, backslash doubled. U+FE0F stays
/// directly after a character that it turns into an emoji.
pub fn escape(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    push_escaped(&mut out, bytes, true);
    out
}

/// `text` escaped as [`escape`] does, its backslashes kept: a message that holds
/// text of others, some of which may be escaped already.
pub fn line(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    push_escaped(&mut out, text.as_bytes(), false);
    out
}

fn push_escaped(out: &mut String, bytes: &[u8], double_backslash: bool) {
    for chunk in bytes.utf8_chunks() {
        let mut after_base = false;
        for c in chunk.valid().chars() {
            match c {
                '\u{fe0f}' if after_base => out.push(c),
                '\\' if double_backslash => out.push_str("\\\\"),
                c if is_control_or_format(c) || is_blank(c) => {
                    out.push_str(&format!("\\u{{{:x}}}", u32::from(c)));
                }
                c => out.push(c),
            }
            after_base = emoji::is_base(c);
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

/// True for a control or format character and the Unicode line and paragraph
/// separators.
pub fn is_control_or_format(c: char) -> bool {
    use unicode_general_category::GeneralCategory::{Format, LineSeparator, ParagraphSeparator};
    c.is_control()
        || matches!(
            unicode_general_category::get_general_category(c),
            Format | LineSeparator | ParagraphSeparator
        )
}

/// True for the other characters that print as nothing or a blank: those with the
/// Unicode property `Default_Ignorable_Code_Point`, which an unassigned one can
/// have too, and the empty Braille pattern.
fn is_blank(c: char) -> bool {
    matches!(
        c,
        '\u{34f}'
            | '\u{115f}'..='\u{1160}'
            | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{2065}'
            | '\u{2800}'
            | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{ffa0}'
            | '\u{fff0}'..='\u{fff8}'
            | '\u{e0000}'..='\u{e0fff}'
    )
}

#[cfg(test)]
mod tests {
    use super::{MAIN_SEPARATOR, Path, escape, is_control_or_format, line, path};

    /// `Default_Ignorable_Code_Point` in
    /// <https://www.unicode.org/Public/17.0.0/ucd/DerivedCoreProperties.txt>,
    /// which 15.0.0 and 16.0.0 give alike.
    const DEFAULT_IGNORABLE: [(u32, u32); 17] = [
        (0xad, 0xad),
        (0x34f, 0x34f),
        (0x61c, 0x61c),
        (0x115f, 0x1160),
        (0x17b4, 0x17b5),
        (0x180b, 0x180f),
        (0x200b, 0x200f),
        (0x202a, 0x202e),
        (0x2060, 0x206f),
        (0x3164, 0x3164),
        (0xfe00, 0xfe0f),
        (0xfeff, 0xfeff),
        (0xffa0, 0xffa0),
        (0xfff0, 0xfff8),
        (0x1_bca0, 0x1_bca3),
        (0x1_d173, 0x1_d17a),
        (0xe_0000, 0xe_0fff),
    ];

    #[test]
    fn every_character_that_prints_as_nothing_is_escaped_and_no_visible_one_is() {
        for c in '\0'..=char::MAX {
            let n = u32::from(c);
            let nothing = DEFAULT_IGNORABLE
                .iter()
                .any(|(a, b)| (*a..=*b).contains(&n));
            let expected = nothing || is_control_or_format(c) || c == '\u{2800}';
            let text = c.to_string();
            let escaped = format!("\\u{{{n:x}}}");
            let want = if expected { &escaped } else { &text };
            assert_eq!(&line(&text), want, "U+{n:04X}");
        }
    }

    #[test]
    fn a_line_keeps_its_backslashes_and_what_is_escaped_in_it() {
        assert_eq!(line("C:\\in\u{3164} a\nb"), "C:\\in\\u{3164} a\\u{a}b");
        assert_eq!(line("a\\u{a}b"), "a\\u{a}b");
    }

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
