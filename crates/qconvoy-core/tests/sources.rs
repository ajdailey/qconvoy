//! Source selection and hashing: `collect` errors for paths it cannot
//! send, a canceled walk, and `hash_file`.

#![allow(clippy::unwrap_used)]

mod common;

use std::path::PathBuf;

use common::*;
use qconvoy_core::cancel::CancelToken;
use qconvoy_core::escape;
use qconvoy_core::sender::{collect, hash_file};

#[test]
fn collect_names_each_path_it_cannot_send_and_keeps_the_rest() {
    let dir = TempDir::new("collect");
    let ok = dir.path().join("ok.txt");
    std::fs::write(&ok, b"x").unwrap();
    let missing = dir.path().join("missing");
    // Extended below on Unix only.
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut paths = vec![ok.clone(), missing.clone()];
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut expected = vec![format!("{}: ", escape::path(&missing))];
    #[cfg(unix)]
    let _socket = {
        let path = dir.path().join("sock");
        let socket = std::os::unix::net::UnixListener::bind(&path).unwrap();
        expected.push(format!("{}: not a file or folder", escape::path(&path)));
        paths.push(path);
        socket
    };
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt;
        let path = dir.path().join(std::ffi::OsStr::from_bytes(b"\xff.txt"));
        std::fs::write(&path, b"x").unwrap();
        expected.push(format!("{}: name is not UTF-8", escape::path(&path)));
        paths.push(path);
    }
    let (items, errors) = collect(&paths, 10, &CancelToken::new());
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].path, ok);
    assert_eq!(errors.len(), expected.len(), "{errors:?}");
    for want in expected {
        assert!(
            errors.iter().any(|e| e.starts_with(&want)),
            "{want} in {errors:?}"
        );
    }
}

#[test]
fn a_canceled_walk_adds_nothing() {
    let dir = TempDir::new("collect-cancel");
    let sub = dir.path().join("d");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(sub.join("a"), b"x").unwrap();
    let token = CancelToken::new();
    token.cancel();
    let (items, errors) = collect(&[sub], 10, &token);
    assert!(items.is_empty() && errors.is_empty(), "{errors:?}");
}

#[cfg(unix)]
#[test]
fn an_unreadable_folder_is_reported_and_the_walk_goes_on() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new("collect-perm");
    let root = dir.path().join("d");
    let locked = root.join("locked");
    std::fs::create_dir_all(&locked).unwrap();
    std::fs::write(root.join("a"), b"x").unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    let readable = std::fs::read_dir(&locked).is_ok();
    let (items, errors) = collect(std::slice::from_ref(&root), 10, &CancelToken::new());
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(items.len(), 1);
    if readable {
        // Root reads any folder.
        assert!(errors.is_empty(), "{errors:?}");
    } else {
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].starts_with(&escape::path(&locked)), "{errors:?}");
    }
}

#[test]
fn hash_file_matches_blake3_and_names_an_open_failure() {
    let dir = TempDir::new("hash");
    let path = dir.path().join("h.bin");
    generate(&path, 3 * MIB + 5, 9);
    let token = CancelToken::new();
    let hash = hash_file(&path, &token).unwrap();
    assert_eq!(hash, *hash_of(&path).as_bytes());
    let missing: PathBuf = dir.path().join("missing");
    let err = hash_file(&missing, &token).unwrap_err();
    assert!(
        err.starts_with(&format!("open {}: ", escape::path(&missing))),
        "{err}"
    );
    token.cancel();
    assert_eq!(hash_file(&path, &token).unwrap_err(), "canceled");
}
