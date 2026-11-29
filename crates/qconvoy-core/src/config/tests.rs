use super::*;
use crate::testutil::TempDir;

#[test]
fn a_valid_file_loads() {
    let dir = TempDir::new("cfg");
    let path = dir.path().join("qconvoy.toml");
    std::fs::write(
        &path,
        "[receive]\naddress = \"127.0.0.1:7470\"\nsessions = 4\n[send]\npeer = \"host.example:7470\"\n",
    )
    .unwrap();
    let loaded = load(&path);
    assert_eq!(loaded.warning, None);
    assert_eq!(loaded.config.receive.sessions, Some(4));
    assert_eq!(
        loaded.config.send.peer.as_deref(),
        Some("host.example:7470")
    );
}

#[test]
fn a_missing_file_loads_the_defaults_silently() {
    let dir = TempDir::new("cfg");
    let loaded = load(&dir.path().join("none.toml"));
    assert_eq!(loaded.config, Config::default());
    assert_eq!(loaded.warning, None);
}

#[test]
fn a_malformed_or_oversized_file_is_kept_as_invalid() {
    let dir = TempDir::new("cfg");
    let path = dir.path().join("qconvoy.toml");
    for content in [
        b"[receive\n".to_vec(),
        b"[receive]\nsessions = \"four\"\n".to_vec(),
        vec![b'#'; MAX_CONFIG as usize + 1],
    ] {
        std::fs::write(&path, &content).unwrap();
        let loaded = load(&path);
        assert_eq!(loaded.config, Config::default());
        assert!(loaded.warning.is_some());
        assert!(!path.exists());
        assert_eq!(std::fs::read(invalid_path(&path)).unwrap(), content);
    }
}

#[test]
fn a_saved_file_loads_back_without_unset_keys() {
    let dir = TempDir::new("cfg");
    let path = dir.path().join("new").join("qconvoy.toml");
    let mut config = Config::default();
    config.send.peer = Some("host.example:7655".into());
    config.send.watch_dir = Some(PathBuf::from("out"));
    save(&path, &config).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("receive"), "{text}");
    assert_eq!(load(&path).config, config);
}

#[test]
fn a_write_over_the_read_limit_is_refused_and_the_file_kept() {
    let dir = TempDir::new("cfg");
    let path = dir.path().join("qconvoy.toml");
    let mut config = Config::default();
    config.send.peer = Some("host.example:7655".into());
    save(&path, &config).unwrap();
    let mut big = config.clone();
    big.send.peer = Some("h".repeat(MAX_CONFIG as usize));
    let e = save(&path, &big).unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::InvalidData);
    assert_eq!(load(&path).config, config);
}
