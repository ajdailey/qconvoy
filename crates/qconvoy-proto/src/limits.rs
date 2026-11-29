//! Fixed sizes and limits of protocol version 1.

/// Bytes per chunk; every chunk but the last of a file is this long.
pub const CHUNK_SIZE: u64 = 32_768;
/// Largest Noise message, and so the largest frame body.
pub const MAX_NOISE_MESSAGE: usize = 65_535;
/// AEAD tag length of a transport message.
pub const TAG_LEN: usize = 16;
/// Largest transport plaintext.
pub const MAX_PLAINTEXT: usize = MAX_NOISE_MESSAGE - TAG_LEN;
/// Longest offered name in bytes.
pub const MAX_NAME: usize = 255;
/// Most extra fields in one `OFFER`.
pub const MAX_EXTRA_FIELDS: usize = 32;
/// Longest extra field key in bytes.
pub const MAX_EXTRA_KEY: usize = 64;
/// Longest extra field value in bytes.
pub const MAX_EXTRA_VALUE: usize = 1024;
/// Longest text in `NAK` or `ERROR` in bytes.
pub const MAX_TEXT: usize = 512;
/// Landed-record retention and the oldest accepted id timestamp, in milliseconds.
pub const ID_WINDOW_PAST_MS: u64 = 7 * 24 * 3600 * 1000;
/// Furthest an id timestamp can be ahead of the receiver's clock, in milliseconds.
pub const ID_WINDOW_FUTURE_MS: u64 = 24 * 3600 * 1000;
/// Default receiver session limit.
pub const DEFAULT_SESSIONS: usize = 16;
/// Connections allowed beyond the session limit.
pub const EXTRA_CONNECTIONS: usize = 8;
/// Advertised resume retention a receiver should use, in seconds.
pub const DEFAULT_RESUME_RETENTION_SECS: u32 = 24 * 3600;
/// Chunks between the starts of two staging-file syncs; a sync waits for the one before it.
pub const SYNC_INTERVAL_CHUNKS: u64 = 2048;

/// Number of chunks in a file of `size` bytes.
pub fn chunk_count(size: u64) -> u64 {
    size.div_ceil(CHUNK_SIZE)
}

/// Length of chunk `index` of a file of `size` bytes, or `None` past the last chunk.
pub fn chunk_len(size: u64, index: u64) -> Option<usize> {
    let start = index.checked_mul(CHUNK_SIZE)?;
    let len = size.checked_sub(start).filter(|left| *left > 0)?;
    usize::try_from(len.min(CHUNK_SIZE)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_arithmetic_covers_boundaries() {
        assert_eq!(chunk_count(0), 0);
        assert_eq!(chunk_count(1), 1);
        assert_eq!(chunk_count(CHUNK_SIZE), 1);
        assert_eq!(chunk_count(CHUNK_SIZE + 1), 2);
        assert_eq!(chunk_len(0, 0), None);
        assert_eq!(chunk_len(CHUNK_SIZE + 1, 0), Some(32_768));
        assert_eq!(chunk_len(CHUNK_SIZE + 1, 1), Some(1));
        assert_eq!(chunk_len(CHUNK_SIZE + 1, 2), None);
        assert_eq!(chunk_len(u64::MAX, u64::MAX), None);
        assert_eq!(MAX_PLAINTEXT, 65_519);
    }
}
