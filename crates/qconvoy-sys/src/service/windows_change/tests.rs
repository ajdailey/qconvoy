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
