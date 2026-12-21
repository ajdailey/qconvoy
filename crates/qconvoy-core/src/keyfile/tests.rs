use super::*;
use crate::testutil::TempDir;

fn key() -> Psk {
    Psk::from_bytes([7; 32])
}

#[test]
fn a_written_key_file_reads_back_with_no_warning() {
    let dir = TempDir::new("key");
    let path = dir.path().join("k.key");
    write_key_file(&path, &key()).unwrap();
    let (psk, warnings) = read_key_file(&path).unwrap();
    assert_eq!(psk, key());
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(
        write_key_file(&path, &key()).is_err(),
        "an existing file is kept"
    );
}

#[cfg(unix)]
#[test]
fn a_key_file_others_can_read_is_warned_about() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new("key");
    let path = dir.path().join("k.key");
    std::fs::write(&path, key().to_key_line()).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    let (_, warnings) = read_key_file(&path).unwrap();
    assert_eq!(warnings.len(), 1);
}

#[cfg(windows)]
#[test]
fn only_the_receive_service_account_is_exempt_from_the_read_warning() {
    use qconvoy_sys::windows_acl::{RECEIVE_SERVICE_SID, apply};
    let dir = TempDir::new("key");
    let path = dir.path().join("k.key");
    write_key_file(&path, &key()).unwrap();
    for (trustee, warned) in [
        (RECEIVE_SERVICE_SID, false),
        ("BU", true),
        ("AU", true),
        ("WD", true),
    ] {
        apply(&path, &format!("D:P(A;;FA;;;OW)(A;;FR;;;{trustee})")).unwrap();
        let (_, warnings) = read_key_file(&path).unwrap();
        assert_eq!(
            warnings.len(),
            usize::from(warned),
            "{trustee}: {warnings:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_fifo_key_path_fails_at_once_without_a_writer() {
    let dir = TempDir::new("key");
    let path = dir.path().join("k.fifo");
    let made = std::process::Command::new("mkfifo").arg(&path).status();
    assert!(made.unwrap().success());
    let start = std::time::Instant::now();
    let err = read_key_file(&path).unwrap_err();
    assert!(start.elapsed() < std::time::Duration::from_secs(2));
    assert!(err.0.ends_with("not a regular file"), "{err}");
}

#[test]
fn an_oversized_or_bad_key_file_fails_without_echoing_it() {
    let dir = TempDir::new("key");
    let big = dir.path().join("big");
    std::fs::write(&big, vec![b'a'; MAX_KEY_FILE as usize + 1]).unwrap();
    assert!(read_key_file(&big).is_err());
    let bad = dir.path().join("bad");
    std::fs::write(&bad, "qconvoy-key-v1:SECRETSECRET").unwrap();
    let err = read_key_file(&bad).unwrap_err();
    assert!(!err.0.contains("SECRET"), "{err}");
}

#[test]
fn the_file_wins_then_the_environment_then_the_prompt() {
    let dir = TempDir::new("key");
    let path = dir.path().join("k.key");
    write_key_file(&path, &key()).unwrap();
    let other = Psk::from_bytes([9; 32]).to_key_text();
    let mut never = || -> io::Result<Option<Zeroizing<String>>> { panic!("prompted") };
    let loaded = load_key(Some(&path), Some(&other), &mut never).unwrap();
    assert_eq!(loaded.psk, key());
    let loaded = load_key(None, Some(&other), &mut never).unwrap();
    assert_eq!(loaded.source, KeySource::Environment);
    let text = key().to_key_text();
    let mut prompt = move || -> io::Result<Option<Zeroizing<String>>> { Ok(Some(text.clone())) };
    let loaded = load_key(None, Some(""), &mut prompt).unwrap();
    assert_eq!(loaded.source, KeySource::Prompt);
    let mut no_tty = || -> io::Result<Option<Zeroizing<String>>> { Ok(None) };
    assert!(load_key(None, None, &mut no_tty).is_err());
}
