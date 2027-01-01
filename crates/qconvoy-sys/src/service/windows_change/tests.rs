use std::path::PathBuf;
use std::process::Command;

use super::*;

/// A temporary folder, removed on drop.
struct Dir(PathBuf);

impl Dir {
    fn new(tag: &str) -> Dir {
        let dir = std::env::temp_dir().join(format!("qconvoy-change-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn whatever_has_the_name_of_a_settings_file_is_deleted_and_a_link_target_stays() {
    let dir = Dir::new("clear");
    let (place, target) = (dir.0.join("mock.toml"), dir.0.join("target"));
    fs::create_dir(&target).unwrap();
    fs::write(target.join("mock.txt"), "mock").unwrap();
    clear(&place).unwrap();

    fs::write(&place, "mock").unwrap();
    clear(&place).unwrap();
    fs::create_dir_all(place.join("sub")).unwrap();
    fs::write(place.join("sub").join("mock.txt"), "mock").unwrap();
    clear(&place).unwrap();
    let made = Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .args([&place, &target])
        .output();
    assert!(made.unwrap().status.success());
    clear(&place).unwrap();
    assert!(place.symlink_metadata().is_err());
    assert_eq!(fs::read(target.join("mock.txt")).unwrap(), b"mock");
}

#[test]
fn a_folder_with_the_temporary_name_does_not_stop_a_write() {
    let dir = Dir::new("new");
    let place = dir.0.join("mock.toml");
    let tmp = dir.0.join("mock.toml.new");
    fs::create_dir_all(tmp.join("sub")).unwrap();
    fs::write(tmp.join("sub").join("mock.txt"), "mock").unwrap();
    super::super::windows::write_file(&place, b"mock", "D:P(A;;FA;;;WD)").unwrap();
    assert_eq!(fs::read(&place).unwrap(), b"mock");
    assert!(!tmp.exists());
}

#[test]
fn a_file_is_in_the_settings_folder_in_any_spelling() {
    let dir = Dir::new("inside");
    let root = dir.0.join("Mock Settings");
    fs::create_dir(&root).unwrap();
    fs::create_dir(dir.0.join("other")).unwrap();
    for made in [false, true] {
        let key = root.join("mock.key");
        if made {
            fs::write(&key, "mock").unwrap();
        }
        let upper = PathBuf::from(key.display().to_string().to_uppercase());
        let around = dir.0.join(r"other\..\Mock Settings\mock.key");
        for file in [key, upper, around] {
            assert!(inside(&root, &file).unwrap(), "{}", file.display());
        }
    }
    for file in ["mock.key", r"other\mock.key", "Mock Settings2"] {
        assert!(!inside(&root, &dir.0.join(file)).unwrap(), "{file}");
    }
}
