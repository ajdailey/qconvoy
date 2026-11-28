//! Escaping of peer-supplied text before it reaches a log or a screen.

/// `bytes` as printable text: invalid UTF-8 as `\xNN`, control and format
/// characters as `\u{N}`, backslash doubled.
pub fn escape(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        for c in chunk.valid().chars() {
            match c {
                '\\' => out.push_str("\\\\"),
                c if c.is_control() || is_format(c) => {
                    out.push_str(&format!("\\u{{{:x}}}", u32::from(c)));
                }
                c => out.push(c),
            }
        }
        for b in chunk.invalid() {
            out.push_str(&format!("\\x{b:02x}"));
        }
    }
    out
}

/// `path` escaped as [`escape`] escapes text, for a path that names a file
/// another user may have created.
pub fn path(path: &std::path::Path) -> String {
    escape(path.as_os_str().as_encoded_bytes())
}

fn is_format(c: char) -> bool {
    unicode_general_category::get_general_category(c)
        == unicode_general_category::GeneralCategory::Format
}

#[cfg(test)]
mod tests {
    use super::escape;

    #[test]
    fn control_format_and_invalid_bytes_are_escaped() {
        assert_eq!(escape(b"a\nb"), "a\\u{a}b");
        assert_eq!(escape("x\u{202e}y".as_bytes()), "x\\u{202e}y");
        assert_eq!(escape(b"\xff\\"), "\\xff\\\\");
        assert_eq!(escape("caf\u{e9}".as_bytes()), "caf\u{e9}");
    }
}
