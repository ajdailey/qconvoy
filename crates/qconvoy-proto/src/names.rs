//! Offered-name validation, the landed-name mapping and collision candidates.
//!
//! The mapping is the same on every platform and follows the Windows naming
//! rules. Nothing here touches a file system.

use unicode_general_category::{GeneralCategory, get_general_category};

use crate::reason::Reason;

const DEVICE_STEMS: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];

/// Maps an offered name to its landed name, or `NAME_INVALID`.
///
/// Refuses invalid UTF-8, an empty name, `.`, `..` and a name containing `/`,
/// `\` or U+0000. Replaces control characters, `<>:"|?*` and Unicode format
/// characters with `_`, removes trailing spaces and periods, and prefixes a
/// Windows device stem with `_`. A name empty after the mapping is refused.
pub fn landed_name(offered: &[u8]) -> Result<String, Reason> {
    let name = std::str::from_utf8(offered).map_err(|_| Reason::NameInvalid)?;
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\', '\0']) {
        return Err(Reason::NameInvalid);
    }
    let mapped: String = name
        .chars()
        .map(|c| if replaced(c) { '_' } else { c })
        .collect();
    let trimmed = mapped.trim_end_matches([' ', '.']);
    if trimmed.is_empty() {
        return Err(Reason::NameInvalid);
    }
    if is_device_stem(trimmed) {
        Ok(format!("_{trimmed}"))
    } else {
        Ok(trimmed.to_string())
    }
}

fn replaced(c: char) -> bool {
    matches!(
        c,
        '\u{1}'..='\u{1f}' | '\u{7f}' | '<' | '>' | ':' | '"' | '|' | '?' | '*'
    ) || get_general_category(c) == GeneralCategory::Format
}

fn is_device_stem(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name);
    if DEVICE_STEMS.iter().any(|d| d.eq_ignore_ascii_case(stem)) {
        return true;
    }
    match stem.as_bytes() {
        [a, b, c, b'1'..=b'9'] => {
            let prefix = [*a, *b, *c];
            prefix.eq_ignore_ascii_case(b"COM") || prefix.eq_ignore_ascii_case(b"LPT")
        }
        _ => false,
    }
}

/// The `n`th name to try for `landed`: `landed` itself for 0, then
/// `<stem> (n)<ext>`, where `<ext>` starts at the last `.` that is not the
/// first character.
pub fn candidate(landed: &str, n: u64) -> String {
    if n == 0 {
        return landed.to_string();
    }
    let split = landed.rfind('.').filter(|i| *i > 0).unwrap_or(landed.len());
    let (stem, ext) = landed.split_at(split);
    format!("{stem} ({n}){ext}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_syntax_and_empty_names_are_refused() {
        for bad in [
            &b""[..],
            b".",
            b"..",
            b"a/b",
            b"a\\b",
            b"a\0b",
            b"\xff",
            b" . ",
            b"...",
        ] {
            assert_eq!(landed_name(bad), Err(Reason::NameInvalid), "{bad:?}");
        }
    }

    #[test]
    fn windows_unsafe_characters_map_to_underscore() {
        assert_eq!(landed_name(b"a:b.txt").as_deref(), Ok("a_b.txt"));
        assert_eq!(landed_name(b"<>:\"|?*").as_deref(), Ok("_______"));
        assert_eq!(landed_name(b"tab\there\x7f").as_deref(), Ok("tab_here_"));
        assert_eq!(
            landed_name("zw\u{200b}sp\u{feff}".as_bytes()).as_deref(),
            Ok("zw_sp_")
        );
        assert_eq!(landed_name(b"report. . ").as_deref(), Ok("report"));
        assert_eq!(
            landed_name("caf\u{e9}.txt".as_bytes()).as_deref(),
            Ok("caf\u{e9}.txt")
        );
    }

    #[test]
    fn device_stems_are_prefixed_in_any_case_with_or_without_extension() {
        for (offered, landed) in [
            ("CON", "_CON"),
            ("nul.txt", "_nul.txt"),
            ("Com1.tar.gz", "_Com1.tar.gz"),
            ("lpt9", "_lpt9"),
            ("aux.", "_aux"),
            ("COM0", "COM0"),
            ("CONSOLE", "CONSOLE"),
            ("LPT10", "LPT10"),
        ] {
            assert_eq!(
                landed_name(offered.as_bytes()).as_deref(),
                Ok(landed),
                "{offered}"
            );
        }
    }

    #[test]
    fn collision_candidates_insert_the_counter_before_the_extension() {
        assert_eq!(candidate("a.txt", 0), "a.txt");
        assert_eq!(candidate("a.txt", 1), "a (1).txt");
        assert_eq!(candidate("a.tar.gz", 2), "a.tar (2).gz");
        assert_eq!(candidate(".bashrc", 1), ".bashrc (1)");
        assert_eq!(candidate("README", 10), "README (10)");
    }
}
