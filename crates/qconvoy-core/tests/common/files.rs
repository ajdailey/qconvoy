//! Temp directories, generated content and file comparison.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use qconvoy_core::sender::Item;
use qconvoy_proto::limits::CHUNK_SIZE;

use super::MIB;

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A fresh directory, removed by `Drop`; removal fails the test when a
/// handle inside it is still open on Windows.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(tag: &str) -> TempDir {
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("qconvoy-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let removed = std::fs::remove_dir_all(&self.0);
        if !std::thread::panicking() {
            removed.unwrap();
        }
    }
}

/// An item for the regular file at `path`, offered as `name`.
pub fn item(path: &Path, name: &str) -> Item {
    Item::new(path.to_path_buf(), name.to_string()).unwrap()
}

/// Writes `size` bytes of seeded pseudo-random content.
pub fn generate(path: &Path, size: u64, seed: u64) {
    let mut f = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let mut x = seed | 1;
    let mut left = size;
    let mut block = vec![0u8; MIB as usize];
    while left > 0 {
        for w in block.as_chunks_mut::<8>().0 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            *w = x.to_le_bytes();
        }
        let n = left.min(block.len() as u64) as usize;
        f.write_all(&block[..n]).unwrap();
        left -= n as u64;
    }
    f.flush().unwrap();
}

pub fn hash_of(path: &Path) -> blake3::Hash {
    let mut h = blake3::Hasher::new();
    h.update_reader(std::fs::File::open(path).unwrap()).unwrap();
    h.finalize()
}

/// Fails when `landed` differs from `src`, naming both lengths and each run
/// of differing chunks with its first differing byte.
pub fn assert_same_file(src: &Path, landed: &Path) {
    let (a, b) = (std::fs::read(src).unwrap(), std::fs::read(landed).unwrap());
    if a == b {
        return;
    }
    let chunk = CHUNK_SIZE as usize;
    let mut runs: Vec<(usize, usize, usize)> = Vec::new();
    for i in 0..a.len().max(b.len()).div_ceil(chunk) {
        let span = i * chunk..(i + 1) * chunk;
        let (x, y) = (
            a.get(span.start..span.end.min(a.len())).unwrap_or_default(),
            b.get(span.start..span.end.min(b.len())).unwrap_or_default(),
        );
        if x == y {
            continue;
        }
        let at = span.start + x.iter().zip(y).take_while(|(p, q)| p == q).count();
        match runs.last_mut() {
            Some(r) if r.1 + 1 == i => r.1 = i,
            _ => runs.push((i, i, at)),
        }
    }
    let zero = |r: &(usize, usize, usize)| {
        b.get(r.0 * chunk..((r.1 + 1) * chunk).min(b.len()))
            .is_some_and(|s| s.iter().all(|&v| v == 0))
    };
    let text: Vec<String> = runs
        .iter()
        .map(|r| {
            format!(
                "chunks {}..={} from byte {} (landed all zero: {})",
                r.0,
                r.1,
                r.2,
                zero(r)
            )
        })
        .collect();
    panic!(
        "{} differs from {}: lengths {} and {}; {}",
        landed.display(),
        src.display(),
        a.len(),
        b.len(),
        text.join("; ")
    );
}
