//! Wall-clock time and fresh message ids.

use std::time::{SystemTime, UNIX_EPOCH};

use qconvoy_proto::id::MessageId;
use zeroize::Zeroizing;

/// Milliseconds since the Unix epoch; 0 for a clock before the epoch.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// A UUIDv7 for now, from the operating system's random source.
pub fn new_id() -> std::io::Result<MessageId> {
    let mut random = [0u8; 10];
    getrandom::fill(&mut random).map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(MessageId::new_v7(now_ms(), random))
}

/// An admission block nonce from the operating system's random source.
pub fn nonce() -> std::io::Result<[u8; 8]> {
    let mut nonce = [0u8; 8];
    getrandom::fill(&mut nonce).map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(nonce)
}

/// 32 bytes from the operating system's random source, zeroized on drop.
pub fn random_key() -> std::io::Result<Zeroizing<[u8; 32]>> {
    let mut key = Zeroizing::new([0u8; 32]);
    getrandom::fill(key.as_mut()).map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(key)
}
