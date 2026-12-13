//! GitHub releases API responses: the fields the update check reads, the
//! channel filter and the release notes as display text.

use qconvoy_core::escape::escape;
use serde::Deserialize;

use super::version::Version;
use crate::prefs::Channel;

/// The release page of a tag is this followed by the tag.
pub const TAG_URL: &str = "https://github.com/ajdailey/qconvoy/releases/tag/";
/// The most release-note characters shown.
pub const MAX_NOTES: usize = 16 * 1024;

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    body: Option<String>,
}

/// A release newer than this build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// Its version.
    pub version: Version,
    /// Release notes, escaped for display and cut at [`MAX_NOTES`].
    pub notes: String,
    /// Its release page, built from the parsed tag.
    pub url: String,
}

fn parse_error(e: &serde_json::Error) -> String {
    format!("unexpected releases response: {e}")
}

/// The newest release `channel` offers in `bytes`, a JSON release object
/// (`/releases/latest`) or an array of them (`/releases`). Drafts and tags
/// that are not versions are skipped; Stable skips pre-releases and release
/// candidates.
pub fn newest(bytes: &[u8], channel: Channel) -> Result<Option<Release>, String> {
    let list: Vec<ApiRelease> = match bytes.iter().find(|b| !b.is_ascii_whitespace()) {
        Some(b'[') => serde_json::from_slice(bytes).map_err(|e| parse_error(&e))?,
        _ => vec![serde_json::from_slice(bytes).map_err(|e| parse_error(&e))?],
    };
    let best = list
        .into_iter()
        .filter(|r| !r.draft)
        .filter_map(|r| Version::parse(&r.tag_name).map(|v| (v, r)))
        .filter(|(v, r)| match channel {
            Channel::Stable => v.is_final() && !r.prerelease,
            Channel::Testing => true,
        })
        .max_by_key(|(v, _)| *v);
    Ok(best.map(|(version, r)| Release {
        version,
        notes: notes(r.body.as_deref().unwrap_or_default()),
        // The tag parsed as a version, so it holds only `v`, digits, `.`,
        // `-dev`, `-rc` and build metadata.
        url: format!("{TAG_URL}{}", r.tag_name),
    }))
}

/// Release notes as display text: each line escaped (control and format
/// characters, bidirectional overrides included), cut at [`MAX_NOTES`].
pub fn notes(body: &str) -> String {
    let mut out = String::new();
    let mut shown = 0usize;
    for line in body.split('\n') {
        let line = escape(line.trim_end_matches('\r').as_bytes());
        let room = MAX_NOTES.saturating_sub(shown);
        let count = line.chars().count();
        if !out.is_empty() {
            out.push('\n');
        }
        if count > room {
            out.extend(line.chars().take(room));
            out.push_str("...");
            break;
        }
        out.push_str(&line);
        shown = shown.saturating_add(count);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"[
        {"tag_name": "continuous", "prerelease": true, "body": "rolling"},
        {"tag_name": "v0.2.0-rc1", "prerelease": true, "body": "candidate"},
        {"tag_name": "v0.3.0", "draft": true},
        {"tag_name": "v0.1.1", "prerelease": false, "body": "fixes\r\nmore"},
        {"tag_name": "v0.1.0", "prerelease": false, "extra": {"nested": [1, 2]}}
    ]"#;

    #[test]
    fn channels_pick_their_newest_release() {
        let stable = newest(LIST.as_bytes(), Channel::Stable).unwrap().unwrap();
        assert_eq!(stable.version.to_string(), "0.1.1");
        assert_eq!(stable.notes, "fixes\nmore");
        assert_eq!(
            stable.url,
            "https://github.com/ajdailey/qconvoy/releases/tag/v0.1.1"
        );
        let testing = newest(LIST.as_bytes(), Channel::Testing).unwrap().unwrap();
        assert_eq!(testing.version.to_string(), "0.2.0-rc1");
        let one = r#"{"tag_name": "v0.1.0", "body": null}"#;
        let latest = newest(one.as_bytes(), Channel::Stable).unwrap().unwrap();
        assert_eq!(latest.notes, "");
        assert_eq!(newest(b"[]", Channel::Testing), Ok(None));
        let only_rolling = r#"[{"tag_name": "continuous", "prerelease": true}]"#;
        assert_eq!(newest(only_rolling.as_bytes(), Channel::Testing), Ok(None));
    }

    #[test]
    fn malformed_responses_are_errors() {
        for bad in [
            &b"not json"[..],
            b"{\"message\": \"Not Found\"}",
            b"[{\"tag_name\": 7}]",
            b"",
        ] {
            assert!(newest(bad, Channel::Stable).is_err());
        }
        let deep = "[".repeat(10_000);
        assert!(newest(deep.as_bytes(), Channel::Stable).is_err());
    }

    #[test]
    fn notes_are_escaped_and_cut() {
        assert_eq!(notes("a\u{202e}b\n\u{7}c"), "a\\u{202e}b\n\\u{7}c");
        let long = "x".repeat(MAX_NOTES + 10);
        let cut = notes(&long);
        assert_eq!(cut.chars().count(), MAX_NOTES + 3);
        assert!(cut.ends_with("..."));
    }
}
