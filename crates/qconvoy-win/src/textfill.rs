//! Long text put into an edit a chunk per timer tick, so no UI task wraps
//! all of it: the 160 KB Licenses text took 37-82 ms to wrap in one call on
//! the Windows runners (measured), close to the 100 ms task bound.

use std::cell::Cell;

use crate::sys::{Hwnd, edits};

/// Bytes a chunk holds at most; it ends after the last line break inside.
pub const CHUNK: usize = 16 * 1024;

/// The timer tick between chunks, in milliseconds; Windows raises it to its
/// 10 ms minimum, so input and painting run between chunks.
pub const TICK_MS: u32 = 1;

/// Text an edit has yet to receive.
pub struct TextFill {
    edit: Hwnd,
    text: String,
    at: Cell<usize>,
}

impl TextFill {
    /// Raises `edit`'s limit to all of `text` and puts in the first chunk.
    /// The caller starts its timer while [`TextFill::done`] is false and
    /// calls [`TextFill::next`] on each tick.
    pub fn start(edit: Hwnd, text: String) -> TextFill {
        edits::set_limit(edit, text.encode_utf16().count());
        let end = chunk_end(&text, 0, CHUNK);
        edit.set_text(&text[..end]);
        TextFill {
            edit,
            text,
            at: Cell::new(end),
        }
    }

    /// Appends the next chunk; true while text remains.
    pub fn next(&self) -> bool {
        let at = self.at.get();
        if at < self.text.len() {
            let end = chunk_end(&self.text, at, CHUNK);
            edits::append(self.edit, &self.text[at..end]);
            self.at.set(end);
        }
        !self.done()
    }

    /// True once the edit holds all of the text.
    pub fn done(&self) -> bool {
        self.at.get() >= self.text.len()
    }

    /// All of the text, filled or not.
    pub fn text(&self) -> &str {
        &self.text
    }
}

/// The end of the chunk of `text` that starts at `at`, at most `max` bytes
/// on: after the last `\n` inside, else at a character boundary that does
/// not split `\r\n`. Always past `at` while text remains.
pub fn chunk_end(text: &str, at: usize, max: usize) -> usize {
    let limit = at.saturating_add(max.max(4));
    if limit >= text.len() {
        return text.len();
    }
    let window = &text.as_bytes()[at..limit];
    if let Some(i) = window.iter().rposition(|b| *b == b'\n') {
        return at.saturating_add(i).saturating_add(1);
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end = end.saturating_sub(1);
    }
    if text.as_bytes().get(end.saturating_sub(1)) == Some(&b'\r') && end.saturating_sub(1) > at {
        end = end.saturating_sub(1);
    }
    end
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunks(text: &str, max: usize) -> Vec<&str> {
        let mut out = Vec::new();
        let mut at = 0;
        while at < text.len() {
            let end = chunk_end(text, at, max);
            assert!(end > at, "a chunk moves on");
            out.push(&text[at..end]);
            at = end;
        }
        out
    }

    #[test]
    fn a_chunk_ends_after_its_last_line_break() {
        assert_eq!(chunks("ab\r\ncd\r\nef", 8), ["ab\r\ncd\r\n", "ef"]);
    }

    #[test]
    fn a_long_line_splits_on_a_character_and_keeps_crlf_whole() {
        let text = format!("{}\r\nz", "\u{e9}".repeat(5));
        let parts = chunks(&text, 5);
        assert_eq!(parts.concat(), text);
        assert!(parts.iter().all(|p| !p.ends_with('\r')), "{parts:?}");
    }

    #[test]
    fn short_text_is_one_chunk() {
        assert_eq!(chunks("abc", CHUNK), ["abc"]);
        assert!(chunks("", CHUNK).is_empty());
    }
}
