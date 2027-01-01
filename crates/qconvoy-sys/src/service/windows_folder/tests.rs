use std::fs;
use std::path::PathBuf;
use std::process::Command;

use windows_sys::Win32::Storage::FileSystem::FILE_GENERIC_READ;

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

/// True when the DACL of `path` names the service.
fn names(path: &Path) -> bool {
    let file = OpenOptions::new()
        .access_mode(READ_CONTROL)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path);
    windows_acl::names(&file.unwrap(), RECEIVE_SERVICE_SID).unwrap()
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
    assert!(!names(&path));
    fs::create_dir(root.join("landing")).unwrap();
    assert!(names(&root.join("landing")));
}

/// The folder of an installed service gets the permissions of a new one, and
/// keeps an ACE that an administrator added.
#[test]
fn the_service_can_change_what_is_in_its_folder_and_not_delete_it() {
    let dir = Dir::new("keep");
    let new = dir.0.join("new");
    if !admin_dir(&dir.0.join("probe"), "D:P(A;;FA;;;BA)") {
        return;
    }
    let sddl = settings_sddl(RECEIVE_SERVICE_SID);
    drop(settings(&new, &sddl).unwrap());
    let aces = |path: &Path| shown(path).replace(&path.display().to_string(), "");
    let wanted = aces(&new);
    assert!(wanted.contains("(DENY)(DE)"), "{wanted}");

    let old = dir.0.join("old");
    let older = sddl.replace(&format!("(D;;SD;;;{RECEIVE_SERVICE_SID})"), "");
    assert_ne!(older, sddl);
    windows_acl::create_dir(&old, &older).unwrap();
    fs::create_dir(old.join("landing")).unwrap();
    // Windows marks an ACE as inherited or not by how it was set.
    let below = || shown(&old.join("landing")).replace("(I)", "");
    let landing = below();
    let _pin = pin(&old, Changers::Anyone).unwrap();
    for _ in 0..2 {
        keep(&old).unwrap();
        assert_eq!(aces(&old), wanted);
        assert_eq!(below(), landing);
    }
    assert!(trusted(&old, Changers::Service).unwrap());

    let own = dir.0.join("own");
    windows_acl::create_dir(&own, &format!("{older}(A;OICI;FR;;;BU)")).unwrap();
    keep(&own).unwrap();
    let listed = aces(&own);
    assert!(listed.contains("(DENY)(DE)"), "{listed}");
    assert_eq!(
        listed.lines().count(),
        wanted.lines().count() + 1,
        "{listed}"
    );
}

/// Setting the DACL of a folder changes what is in it, and nothing that a
/// junction in it leads to.
#[test]
fn a_junction_inside_a_folder_passes_no_permission_on() {
    let dir = Dir::new("inside");
    if !admin_dir(&dir.0.join("admins"), "D:P(A;OICI;FA;;;BA)") {
        return;
    }
    // It inherits, so it would take more.
    let target = dir.0.join("admins").join("target");
    fs::create_dir_all(target.join("sub")).unwrap();
    fs::write(target.join("mock.txt"), "mock").unwrap();
    let paths = [target.clone(), target.join("sub"), target.join("mock.txt")];
    let before = paths.each_ref().map(|path| shown(path));

    let landing = dir.0.join("landing");
    fs::create_dir_all(landing.join("plain")).unwrap();
    let root = dir.0.join("root");
    drop(settings(&root, &settings_sddl(RECEIVE_SERVICE_SID)).unwrap());
    fs::create_dir(root.join("plain")).unwrap();
    for folder in [&landing, &root] {
        for link in [folder.join("link"), folder.join("plain").join("link")] {
            let made = Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .args([&link, &target])
                .output();
            assert!(made.unwrap().status.success());
        }
    }
    let host = crate::service::windows::Windows;
    host.folder(&landing, &root, RECEIVE_SERVICE_SID).unwrap();
    windows_acl::apply(&root, "O:BAD:P(A;OICI;FA;;;BA)(A;OICI;FR;;;WD)").unwrap();
    drop(settings(&root, &settings_sddl(RECEIVE_SERVICE_SID)).unwrap());
    for folder in [&landing, &root] {
        assert!(names(&folder.join("plain")), "{}", folder.display());
    }
    assert_eq!(paths.each_ref().map(|path| shown(path)), before);
}

/// The files that `service install` writes pass, and so do the ones of 0.1.0,
/// which have the same owner and DACL.
#[test]
fn only_a_file_that_administrators_alone_can_change_is_used() {
    let dir = Dir::new("file");
    let root = dir.0.join("root");
    if !admin_dir(&root, &service_dacl()) {
        return;
    }
    let read = format!("(A;;FR;;;{RECEIVE_SERVICE_SID})");
    let user = windows_acl::account_sid(&std::env::var("USERNAME").unwrap()).unwrap();
    for (n, (sddl, why)) in [
        (format!("O:BAD:P(A;;FA;;;BA){read}"), ""),
        (format!("O:SYD:P(A;;FA;;;SY){read}"), ""),
        (
            format!("O:{user}D:P(A;;FA;;;BA){read}"),
            "is not owned by Administrators or SYSTEM",
        ),
        // What the file of an editor that replaces it inherits.
        (
            format!("O:BAD:(A;;FA;;;BA)(A;;0x1301bf;;;{RECEIVE_SERVICE_SID})"),
            "can be changed by accounts other than Administrators and SYSTEM",
        ),
        (
            "O:BAD:P(A;;FA;;;BA)(A;;0x2;;;WD)".into(),
            "can be changed by accounts other than Administrators and SYSTEM",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let file = root.join(format!("mock{n}"));
        write_file(&file, b"mock", "D:P(A;;FA;;;BA)").unwrap();
        // Another owner than the process's own takes a right that an elevated
        // administrator has to enable first.
        if let Err(e) = windows_acl::apply(&file, &sddl) {
            assert!(sddl.starts_with("O:SY"), "{sddl}: {e}");
            continue;
        }
        match trusted_file(&file) {
            Ok(there) => assert!(there && why.is_empty(), "{sddl}"),
            Err(e) => assert_eq!(e.to_string(), format!("{} {why}", file.display())),
        }
    }
    assert!(!trusted_file(&root.join("missing")).unwrap());
    assert!(open_trusted(&root.join("missing")).unwrap().is_none());

    let (place, other) = (root.join("linked"), root.join("other"));
    write_file(&place, b"mock", "D:P(A;;FA;;;BA)").unwrap();
    windows_acl::apply(&place, "O:BAD:P(A;;FA;;;BA)").unwrap();
    let held = open_trusted(&place).unwrap().unwrap();
    assert_eq!(std::io::read_to_string(&held).unwrap(), "mock");
    drop(held);
    fs::hard_link(&place, &other).unwrap();
    for file in [&place, &other] {
        let why = format!("{} has more than one hard link", file.display());
        assert_eq!(text(trusted_file(file)), why);
        assert_eq!(open_trusted(file).unwrap_err().to_string(), why);
    }
    fs::remove_file(&other).unwrap();
    assert!(trusted_file(&place).unwrap());
    fs::create_dir(root.join("folder")).unwrap();
    assert!(text(trusted_file(&root.join("folder"))).ends_with("is not a file"));
}
