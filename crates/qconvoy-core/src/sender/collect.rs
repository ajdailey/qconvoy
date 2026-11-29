//! The files a send names: files as given, folders walked.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use log::debug;

use crate::cancel::CancelToken;
use crate::escape;
use crate::sender::{Item, offered_name};

/// The files under `paths`: files as given, folders walked without
/// following symbolic links, each file once, in path order. A link named in
/// `paths` is followed here, once; the item holds its target. The walk stops
/// early when `token` is canceled, and after `max` files with an error saying
/// so. Errors name the path.
pub fn collect(paths: &[PathBuf], max: usize, token: &CancelToken) -> (Vec<Item>, Vec<String>) {
    // Source path -> the path its offered name comes from.
    let mut files = BTreeMap::new();
    let mut errors = Vec::new();
    for path in paths {
        if files.len() >= max {
            break;
        }
        match fs::metadata(path) {
            Ok(m) if m.is_file() => match link_target(path) {
                Ok(real) => {
                    files.insert(real, path.clone());
                }
                Err(e) => errors.push(format!("{}: {e}", escape::path(path))),
            },
            Ok(m) if m.is_dir() => walk(path, max, &mut files, &mut errors, token),
            Ok(_) => errors.push(format!("{}: not a file or folder", escape::path(path))),
            Err(e) => errors.push(format!("{}: {e}", escape::path(path))),
        }
    }
    if files.len() >= max {
        errors.push(format!("more than {max} files; the rest are not added"));
    }
    let mut items = Vec::new();
    for (path, named) in files {
        match named_item(path, &named) {
            Ok(i) => items.push(i),
            Err(e) => errors.push(e),
        }
    }
    (items, errors)
}

/// `<settings>/outbox/<hash of the peer address>`: one outbox per receiver,
/// so an id pending at one receiver is not finished by a landing at another.
pub fn default_outbox(settings_dir: &Path, peer: &str) -> PathBuf {
    let hash = blake3::hash(peer.as_bytes()).to_hex();
    settings_dir
        .join("outbox")
        .join(hash.get(..16).unwrap_or_default())
}

/// `path`, or the file it links to.
fn link_target(path: &Path) -> io::Result<PathBuf> {
    if fs::symlink_metadata(path)?.file_type().is_symlink() {
        fs::canonicalize(path)
    } else {
        Ok(path.to_path_buf())
    }
}

/// The item for the regular file at `path`, offered under the final
/// component of `named`. The error names `named`.
pub fn named_item(path: PathBuf, named: &Path) -> Result<Item, String> {
    let Some(name) = offered_name(named) else {
        return Err(format!("{}: name is not UTF-8", escape::path(named)));
    };
    Item::new(path, name).map_err(|e| format!("{}: {e}", escape::path(named)))
}

fn walk(
    root: &Path,
    max: usize,
    files: &mut BTreeMap<PathBuf, PathBuf>,
    errors: &mut Vec<String>,
    token: &CancelToken,
) {
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) => {
                errors.push(format!("{}: {e}", escape::path(&dir)));
                continue;
            }
        };
        for entry in entries.flatten() {
            if token.is_canceled() || files.len() >= max {
                return;
            }
            let path = entry.path();
            match entry.file_type() {
                Ok(t) if t.is_file() => {
                    files.insert(path.clone(), path);
                }
                Ok(t) if t.is_dir() => dirs.push(path),
                Ok(t) if t.is_symlink() => debug!("{}: symbolic link skipped", escape::path(&path)),
                Ok(_) => debug!("{}: not a regular file; skipped", escape::path(&path)),
                Err(e) => errors.push(format!("{}: {e}", escape::path(&path))),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    #[test]
    fn a_walk_stops_at_the_cap_and_says_so() {
        let dir = TempDir::new("col");
        let sub = dir.path().join("d");
        std::fs::create_dir_all(sub.join("e")).unwrap();
        for name in ["a", "b", "e/c"] {
            std::fs::write(sub.join(name), b"x").unwrap();
        }
        let token = CancelToken::new();
        let (items, errors) = collect(std::slice::from_ref(&sub), 10, &token);
        assert_eq!((items.len(), errors.len()), (3, 0));
        let (items, errors) = collect(&[sub], 2, &token);
        assert_eq!(items.len(), 2);
        assert_eq!(errors, vec!["more than 2 files; the rest are not added"]);
    }
}
