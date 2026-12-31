use std::fs;
use std::path::PathBuf;
use std::process::Command;

use super::*;
use crate::service::windows::{settings_sddl, write_file};

/// A temporary folder, removed on drop.
struct Dir(PathBuf);

impl Dir {
    fn new(tag: &str) -> Dir {
        let dir = std::env::temp_dir().join(format!("qconvoy-folder-{tag}-{}", std::process::id()));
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

/// Creates `dir` owned by Administrators; false for an account that is not an
/// elevated administrator, which the CI runners are.
fn admin_dir(dir: &Path, dacl: &str) -> bool {
    match windows_acl::create_dir(dir, &format!("O:BA{dacl}")) {
        Ok(()) => true,
        Err(e) => {
            assert!(std::env::var_os("CI").is_none(), "{e}");
            false
        }
    }
}

fn service_dacl() -> String {
    settings_sddl(RECEIVE_SERVICE_SID).replace("O:BA", "")
}

/// What `icacls` prints for `path`.
fn shown(path: &Path) -> String {
    let out = Command::new("icacls").arg(path).output().unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn text<T>(result: io::Result<T>) -> String {
    result.map(drop).unwrap_err().to_string()
}

#[test]
fn a_junction_in_place_of_the_settings_folder_is_refused_and_its_target_unchanged() {
    let dir = Dir::new("junction");
    let (target, root) = (dir.0.join("target"), dir.0.join("root"));
    if !admin_dir(&target, "D:P(A;OICI;FA;;;BA)") {
        return;
    }
    let file = target.join("mock.txt");
    fs::write(&file, "mock").unwrap();
    let made = Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .args([&root, &target])
        .output();
    assert!(made.unwrap().status.success());

    for changers in [Changers::Anyone, Changers::Service] {
        let e = pin(&root, changers).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::PermissionDenied);
        assert!(e.to_string().contains("is a link or junction"), "{e}");
    }
    assert!(text(settings(&root, &settings_sddl(RECEIVE_SERVICE_SID))).contains("junction"));
    assert_eq!(fs::read_to_string(&file).unwrap(), "mock");
    assert_eq!(fs::read_dir(&target).unwrap().count(), 1);
    assert!(trusted(&target, Changers::Nobody).unwrap(), "same DACL");
}

#[test]
fn a_folder_that_others_own_or_can_change_is_refused() {
    let dir = Dir::new("others");
    let user = windows_acl::account_sid(&std::env::var("USERNAME").unwrap()).unwrap();
    let own = dir.0.join("own");
    windows_acl::create_dir(
        &own,
        &format!("O:{user}D:P(A;OICI;FA;;;BA)(A;OICI;FA;;;WD)"),
    )
    .unwrap();
    for changers in [Changers::Anyone, Changers::Service, Changers::Nobody] {
        assert!(text(pin(&own, changers)).contains("is not owned by Administrators"));
    }
    assert!(text(settings(&own, &settings_sddl(RECEIVE_SERVICE_SID))).contains("is not owned"));
    assert_eq!(fs::read_dir(&own).unwrap().count(), 0, "nothing written");

    for (n, (ace, changeable)) in [
        ("(A;OICI;0x1301bf;;;AU)", true),
        ("(A;;0x2;;;BU)", true),
        ("(A;;0x4;;;WD)", true),
        ("(A;;SD;;;BU)", true),
        ("(A;;WD;;;BU)", true),
        ("(A;OICIIO;FA;;;CO)", false),
        ("(A;OICI;FRFX;;;BU)", false),
        ("(D;OICI;FA;;;BG)", false),
        ("(A;OICI;FA;;;SY)", false),
    ]
    .into_iter()
    .enumerate()
    {
        let root = dir.0.join(format!("root{n}"));
        // A denied ACE comes first.
        if !admin_dir(&root, &format!("D:P{ace}(A;OICI;FA;;;BA)")) {
            return;
        }
        let refused = trusted(&root, Changers::Service);
        assert_eq!(refused.is_err(), changeable, "{ace}: {refused:?}");
        if changeable {
            assert!(text(refused).contains("can be changed by accounts other than"));
        }
        assert!(trusted(&root, Changers::Anyone).unwrap(), "{ace}");
    }
}

#[test]
fn a_pinned_settings_folder_keeps_its_name_whatever_the_service_opens() {
    let dir = Dir::new("pin");
    let (root, other) = (dir.0.join("root"), dir.0.join("other"));
    assert!(pin(&root, Changers::Service).unwrap().is_none(), "missing");
    // The folder of an earlier installation, its service removed.
    if !admin_dir(&root, &service_dacl()) {
        return;
    }
    assert!(trusted(&root, Changers::Nobody).is_err(), "the service's");
    let exclusive = OpenOptions::new()
        .access_mode(FILE_GENERIC_READ)
        .share_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(&root)
        .unwrap();
    let pinned = pin(&root, Changers::Service).unwrap().unwrap();
    drop(exclusive);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
    assert!(fs::rename(&root, &other).is_err());
    assert!(fs::remove_dir(&root).is_err());
    assert!(fs::rename(&dir.0, dir.0.with_extension("moved")).is_err());

    // What a command does by name while it holds the folder.
    let held = settings(&root, &settings_sddl(RECEIVE_SERVICE_SID)).unwrap();
    write_file(&root.join("mock.key"), b"one", "D:P(A;;FA;;;BA)").unwrap();
    write_file(&root.join("mock.key"), b"two", "D:P(A;;FA;;;BA)").unwrap();
    assert_eq!(fs::read(root.join("mock.key")).unwrap(), b"two");
    crate::file::sync_dir(&root).unwrap();
    fs::create_dir(root.join("saved")).unwrap();
    fs::rename(root.join("mock.key"), root.join("saved").join("mock.key")).unwrap();
    fs::remove_dir_all(root.join("saved")).unwrap();

    drop((held, pinned));
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    fs::rename(&root, &other).unwrap();
}

#[test]
fn a_new_settings_folder_and_its_files_have_their_dacl_from_the_start() {
    let dir = Dir::new("new");
    let root = dir.0.join("root");
    if !admin_dir(&dir.0.join("probe"), "D:P(A;;FA;;;BA)") {
        return;
    }
    let sddl = settings_sddl(RECEIVE_SERVICE_SID);
    drop(settings(&root, &sddl).unwrap());
    assert!(trusted(&root, Changers::Service).unwrap());
    // Marked as inherited, so a later change of the folder's DACL reaches them.
    let child = root.join("child");
    fs::create_dir(&child).unwrap();
    let listed = shown(&child);
    assert_eq!(listed.matches("(OI)(CI)").count(), 2, "{listed}");
    assert_eq!(listed.matches("(I)(OI)(CI)").count(), 2, "{listed}");
    assert!(trusted(&root, Changers::Nobody).is_err(), "the service");
    // One that a removed service left with another DACL gets this one.
    windows_acl::apply(&root, "O:BAD:P(A;OICI;FA;;;BA)(A;OICI;FR;;;WD)").unwrap();
    let _held = settings(&root, &sddl).unwrap();
    assert!(trusted(&root, Changers::Nobody).is_err(), "the service");

    let path = root.join("mock.key");
    let file = windows_acl::create_file(&path, "D:P(A;;FA;;;BA)", false).unwrap();
    assert!(
        File::open(&path).is_err(),
        "no other handle until it closes"
    );
    drop(file);
    let e = windows_acl::create_file(&path, "D:P(A;;FA;;;BA)", false).unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
    let file = File::open(&path).unwrap();
    assert!(!windows_acl::readable_by_others(&file).unwrap());
    // Nothing is inherited from the folder, whose service ACE is.
    assert!(!windows_acl::names(&path, RECEIVE_SERVICE_SID).unwrap());
    fs::create_dir(root.join("landing")).unwrap();
    assert!(windows_acl::names(&root.join("landing"), RECEIVE_SERVICE_SID).unwrap());
}

#[test]
fn a_landing_folder_is_granted_while_held_and_a_junction_is_refused() {
    let dir = Dir::new("grant");
    let (landing, link) = (dir.0.join("landing"), dir.0.join("link"));
    fs::create_dir(&landing).unwrap();
    let held = hold(&landing).unwrap().unwrap();
    windows_acl::grant(&landing, RECEIVE_SERVICE_SID, 0x0013_01BF).unwrap();
    assert!(windows_acl::names(&landing, RECEIVE_SERVICE_SID).unwrap());
    windows_acl::revoke(&landing, RECEIVE_SERVICE_SID).unwrap();
    assert!(!windows_acl::names(&landing, RECEIVE_SERVICE_SID).unwrap());
    assert!(fs::rename(&landing, &link).is_err());
    drop(held);
    let made = Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .args([&link, &landing])
        .output();
    assert!(made.unwrap().status.success());
    let host = crate::service::windows::Windows;
    let e = host.folder(&link, &dir.0.join("root"), RECEIVE_SERVICE_SID);
    assert!(text(e).ends_with("is a link or junction"));
    assert!(!windows_acl::names(&landing, RECEIVE_SERVICE_SID).unwrap());
    fs::write(dir.0.join("file"), "mock").unwrap();
    assert!(text(hold(&dir.0.join("file"))).ends_with("is not a folder"));
}
