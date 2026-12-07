//! Offered-name validation, the landed-name mapping and collision candidates.
//!
//! The mapping is the same on every platform and follows the Windows naming
//! rules. Nothing here touches a file system.

use unicode_general_category::{GeneralCategory, get_general_category};

use crate::limits::MAX_NAME;
use crate::reason::Reason;

const DEVICE_STEMS: [&str; 6] = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"];

/// The digits that follow `COM` or `LPT` in a device name: 0 to 9 and the
/// superscripts 1, 2 and 3 (U+00B9, U+00B2, U+00B3).
const PORT_DIGITS: &str = "0123456789\u{b9}\u{b2}\u{b3}";

/// Maps an offered name to its landed name, or `NAME_INVALID`.
///
/// Refuses invalid UTF-8, an empty name, `.`, `..` and a name containing `/`,
/// `\` or U+0000. Replaces control characters, `<>:"|?*` and Unicode format
/// characters with `_`, removes trailing spaces and periods, and prefixes a
/// Windows device stem (`CON`, `PRN`, `AUX`, `NUL`, `CONIN$`, `CONOUT$`, and
/// `COM` or `LPT` followed by a digit 0 to 9 or a superscript 1 to 3) with `_`, shortening the stem when the prefix takes the
/// name past 255 bytes. A name empty after the mapping is refused.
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
        Ok(fit(&format!("_{trimmed}"), ""))
    } else {
        Ok(fit(trimmed, ""))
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
    let (Some(prefix), Some(port)) = (stem.get(..3), stem.get(3..)) else {
        return false;
    };
    let mut digits = port.chars();
    (prefix.eq_ignore_ascii_case("COM") || prefix.eq_ignore_ascii_case("LPT"))
        && digits.next().is_some_and(|d| PORT_DIGITS.contains(d))
        && digits.next().is_none()
}

/// The `n`th name to try for `landed`: `landed` itself for 0, then
/// `<stem> (n)<ext>`, where `<ext>` starts at the last `.` that is not the
/// first character. The result is at most 255 bytes; see [`fit`].
pub fn candidate(landed: &str, n: u64) -> String {
    if n == 0 {
        return landed.to_string();
    }
    fit(landed, &format!(" ({n})"))
}

/// `<stem><suffix><ext>` in at most 255 bytes, shortening `<stem>` at its end
/// on a character boundary. When `<ext>` and `suffix` leave no room for the
/// first character of `<stem>`, the whole name is shortened and `suffix`
/// appended.
fn fit(name: &str, suffix: &str) -> String {
    let split = name.rfind('.').filter(|i| *i > 0).unwrap_or(name.len());
    let (stem, ext) = name.split_at(split);
    let room = MAX_NAME
        .saturating_sub(ext.len())
        .saturating_sub(suffix.len());
    let first = stem.chars().next().map_or(0, char::len_utf8);
    // `floor_char_boundary` returns a boundary, so `get` always succeeds.
    if room >= first {
        let stem = stem
            .get(..stem.floor_char_boundary(room))
            .unwrap_or_default();
        format!("{stem}{suffix}{ext}")
    } else {
        let end = name.floor_char_boundary(MAX_NAME.saturating_sub(suffix.len()));
        let whole = name.get(..end).unwrap_or_default();
        format!("{whole}{suffix}")
    }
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
            ("COM0", "_COM0"),
            ("lpt0.log", "_lpt0.log"),
            ("COM\u{b9}", "_COM\u{b9}"),
            ("com\u{b2}.txt", "_com\u{b2}.txt"),
            ("LPT\u{b3}", "_LPT\u{b3}"),
            ("CONIN$", "_CONIN$"),
            ("conout$.txt", "_conout$.txt"),
            ("CONSOLE", "CONSOLE"),
            ("LPT10", "LPT10"),
            ("COM\u{b4}", "COM\u{b4}"),
            ("COM\u{b9}\u{b9}", "COM\u{b9}\u{b9}"),
            ("CONIN", "CONIN"),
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

    #[test]
    fn long_names_shorten_the_stem_to_255_bytes() {
        let long_ext = format!("CON.{}", "x".repeat(251));
        assert_eq!(
            landed_name(long_ext.as_bytes()),
            Ok(format!("_CO.{}", "x".repeat(251)))
        );
        let ascii = format!("{}.txt", "a".repeat(251));
        assert_eq!(candidate(&ascii, 1), format!("{} (1).txt", "a".repeat(247)));
        let accented = format!("{}.txt", "\u{e9}".repeat(125));
        let shortened = candidate(&accented, 1);
        assert_eq!(shortened, format!("{} (1).txt", "\u{e9}".repeat(123)));
        assert_eq!(shortened.len(), 254);
        let no_room = format!("a.{}", "x".repeat(253));
        assert_eq!(candidate(&no_room, 1), format!("a.{} (1)", "x".repeat(249)));
        for n in [1, 99, u64::MAX] {
            assert!(candidate(&no_room, n).len() <= 255);
            assert!(candidate(&ascii, n).len() <= 255);
        }
    }
}
