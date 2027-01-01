use std::fs;
use std::os::windows::fs::symlink_dir;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use windows_sys::Win32::Storage::FileSystem::{FILE_WRITE_ATTRIBUTES, GetShortPathNameW};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::{FSCTL_DELETE_REPARSE_POINT, FSCTL_SET_REPARSE_POINT};

use super::*;
use crate::service::windows::{EDIT, READ, Windows};
use crate::windows_acl::{self, RECEIVE_SERVICE_SID};

const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;

/// A temporary folder, removed on drop.
pub(crate) struct Dir(pub PathBuf);

impl Dir {
    pub fn new(tag: &str) -> Dir {
        let name = format!("qconvoy-path-{tag}-{}", std::process::id());
        // The path has no link and no 8.3 name.
        let dir = fs::canonicalize(std::env::temp_dir()).unwrap().join(name);
        let dir = PathBuf::from(plain(&dir));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }

    pub fn at(&self, path: &str) -> PathBuf {
        self.0.join(path)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn cmd(line: &str) -> String {
    let out = Command::new("cmd")
        .arg("/d")
        .arg("/c")
        .args(line.split('|'))
        .output();
    let out = out.unwrap();
    assert!(out.status.success(), "{line}: {out:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain(Some(0)).collect()
}

pub(crate) fn short_name(path: &Path) -> PathBuf {
    let mut text = [0u16; 1024];
    // SAFETY: the path is NUL-terminated; `text` holds 1024 characters.
    let len =
        unsafe { GetShortPathNameW(wide(path.as_os_str()).as_ptr(), text.as_mut_ptr(), 1024) };
    PathBuf::from(String::from_utf16(&text[..len as usize]).unwrap())
}

/// Makes the empty folder `dir` a junction to `target`, or a plain folder
/// again, without another name for it at any moment.
fn turn(dir: &Path, target: Option<&Path>) -> io::Result<()> {
    let file = OpenOptions::new()
        .access_mode(FILE_WRITE_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(dir)?;
    let mut data = Vec::new();
    if let Some(target) = target {
        let name = wide(OsStr::new(&format!(r"\??\{}", target.display())));
        let len = u16::try_from(name.len() * 2).unwrap();
        for value in [0, len - 2, len, 0] {
            data.extend(u16::to_le_bytes(value));
        }
        data.extend(name.iter().flat_map(|c| c.to_le_bytes()));
        data.extend([0, 0]);
    }
    let mut buffer = IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes().to_vec();
    buffer.extend(u32::try_from(data.len()).unwrap().to_le_bytes());
    buffer.extend(data);
    let code = if target.is_some() {
        FSCTL_SET_REPARSE_POINT
    } else {
        FSCTL_DELETE_REPARSE_POINT
    };
    let mut returned = 0;
    // SAFETY: the handle belongs to `file`; `buffer` holds the length passed;
    // no output buffer; the call is synchronous.
    let ok = unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            code,
            buffer.as_ptr().cast(),
            u32::try_from(buffer.len()).unwrap(),
            ptr::null_mut(),
            0,
            &mut returned,
            ptr::null_mut(),
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

pub(crate) fn junction(link: &Path, target: &Path) {
    cmd(&format!(
        "mklink|/J|{}|{}",
        link.display(),
        target.display()
    ));
}

/// No folder is trusted.
fn walk(dir: &Path, create: bool) -> io::Result<Option<File>> {
    open(dir, Path::new(r"Q:\none"), READ, create)
}

fn count(dir: &Path) -> usize {
    fs::read_dir(dir).unwrap().count()
}

#[test]
fn a_link_at_any_level_is_refused_with_the_real_folder_and_nothing_is_created() {
    let dir = Dir::new("link");
    let (real, data) = (dir.at("real"), dir.at("data"));
    fs::create_dir_all(real.join("sub")).unwrap();
    junction(&data, &real);
    junction(&dir.at("lost"), &dir.at("gone"));
    let mut links = vec![data.clone()];
    // Creating a symbolic link needs a right that not every account has.
    if symlink_dir("real", dir.at("symbolic")).is_ok() {
        links.push(dir.at("symbolic"));
    }
    for link in links {
        for (below, create) in [
            ("", true),
            ("sub", true),
            (r"sub\new\in", true),
            ("new", false),
        ] {
            let e = walk(&link.join(below), create).unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::InvalidInput);
            let named = if below.is_empty() {
                real.clone()
            } else {
                real.join(below)
            };
            assert_eq!(
                e.to_string(),
                format!(
                    "{} is a link or junction; without it, the path of the folder is {}",
                    link.display(),
                    named.display()
                )
            );
        }
    }
    let e = walk(&dir.at(r"lost\in"), true).unwrap_err();
    assert!(e.to_string().contains("is a link or junction"), "{e}");
    assert!(!dir.at("gone").exists());

    fs::create_dir(dir.at("lines")).unwrap();
    turn(&dir.at("lines"), Some(Path::new("C:\\mock\nsecond line"))).unwrap();
    let e = walk(&dir.at("lines"), false).unwrap_err().to_string();
    assert!(e.ends_with(r"folder is C:\mock\u{a}second line"), "{e}");
    turn(&dir.at("lines"), None).unwrap();

    assert_eq!((count(&real), count(&real.join("sub"))), (1, 0));

    // A new installation and a change take the same walk.
    let e = Windows.folder(&data.join("sub"), &dir.at("root"), RECEIVE_SERVICE_SID);
    assert!(e.unwrap_err().to_string().contains("is a link or junction"));
    let sub = walk(&real.join("sub"), false).unwrap().unwrap();
    assert!(!windows_acl::names(&sub, RECEIVE_SERVICE_SID).unwrap());

    // The caller has checked the path of a trusted folder.
    let inside = open(&data.join("sub"), &data.join("sub"), READ, false).unwrap();
    assert!(inside.is_some());

    fs::write(dir.at("file"), "mock").unwrap();
    for below in ["file", r"file\in"] {
        let e = walk(&dir.at(below), true).unwrap_err().to_string();
        assert!(e.ends_with("file is not a folder"), "{e}");
    }
}

#[test]
fn missing_folders_are_created_and_every_spelling_of_a_path_is_accepted() {
    let dir = Dir::new("names");
    let landing = dir.at(r"Long Folder Name\in");
    assert!(walk(&landing, false).unwrap().is_none());
    assert_eq!(count(&dir.0), 0);
    drop(walk(&landing, true).unwrap().unwrap());
    assert!(landing.is_dir());

    let open = |path: &Path| {
        let e = format!("{}", path.display());
        let file = walk(path, false).unwrap_or_else(|why| panic!("{e}: {why}"));
        plain(&final_path(&file.expect(&e), VOLUME_NAME_DOS).unwrap())
    };
    let real = landing.display().to_string();
    assert_eq!(open(&landing), real);
    assert_eq!(open(Path::new(&real.to_uppercase())), real);
    assert_eq!(open(Path::new(&format!(r"\\?\{real}"))), real);
    assert_eq!(open(&dir.at(r"Other\..\Long Folder Name\.\in")), real);
    // The same path when the volume has no 8.3 names.
    let short = short_name(&landing);
    println!("8.3 name {}", short.display());
    assert_eq!(open(&short), real);

    let mut deep = dir.at("deep");
    for _ in 0..3 {
        deep.push("d".repeat(120));
    }
    drop(walk(&deep, true).unwrap().unwrap());
    assert!(deep.is_dir());

    // A drive root as the parent, and a drive that stands for a folder.
    let root = dir.0.ancestors().last().unwrap();
    let below = root.join(format!("qconvoy-path-root-{}", std::process::id()));
    drop(walk(&below, true).unwrap().unwrap());
    fs::remove_dir(&below).unwrap();
    assert!(walk(root, false).unwrap().is_some());
    cmd(&format!("subst|Q:|{}", dir.0.display()));
    let there = walk(Path::new(r"Q:\Long Folder Name\in"), false).map(|f| f.is_some());
    let made = walk(Path::new(r"Q:\by drive\in"), true).map(|f| f.is_some());
    cmd("subst|Q:|/D");
    assert!(there.unwrap() && made.unwrap());
    assert!(dir.at(r"by drive\in").is_dir());
}

#[test]
fn the_dacl_changes_through_the_handle_which_keeps_the_folder_in_place() {
    let dir = Dir::new("grant");
    let (landing, other) = (dir.at("landing"), dir.at("other"));
    fs::create_dir_all(landing.join("sub")).unwrap();
    let folder = open(&landing, Path::new(r"Q:\none"), EDIT, false)
        .unwrap()
        .unwrap();
    assert!(fs::rename(&landing, &other).is_err());
    assert!(fs::rename(&dir.0, dir.0.with_extension("moved")).is_err());
    let sub = walk(&landing.join("sub"), false).unwrap().unwrap();
    windows_acl::grant(&folder, RECEIVE_SERVICE_SID, 0x0013_01BF).unwrap();
    for file in [&folder, &sub] {
        assert!(windows_acl::names(file, RECEIVE_SERVICE_SID).unwrap());
    }
    windows_acl::revoke(&folder, RECEIVE_SERVICE_SID).unwrap();
    for file in [&folder, &sub] {
        assert!(!windows_acl::names(file, RECEIVE_SERVICE_SID).unwrap());
    }
}

/// Another process puts a junction in the place of the folder above, and turns
/// the folder itself into one, again and again.
#[test]
#[allow(clippy::disallowed_methods, reason = "a test thread")]
fn a_folder_swapped_during_the_walk_leads_nowhere_else() {
    let dir = Dir::new("swap");
    let (data, moved, target) = (dir.at("data"), dir.at("moved"), dir.at("target"));
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(&target).unwrap();
    let link = dir.at("link");
    junction(&link, &target);
    let (done, turned) = (AtomicBool::new(false), AtomicU32::new(0));
    let (mut paths, mut refused) = (Vec::new(), 0);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(Ordering::SeqCst) {
                if fs::rename(&data, &moved).is_ok() {
                    let linked = fs::rename(&link, &data).is_ok();
                    while linked && fs::rename(&data, &link).is_err() {}
                    while fs::rename(&moved, &data).is_err() {}
                }
                if turn(&data, Some(&target)).is_ok() {
                    turned.fetch_add(1, Ordering::SeqCst);
                    while turn(&data, None).is_err() {}
                }
            }
        });
        for _ in 0..300 {
            match walk(&data.join("in"), true) {
                Ok(folder) => {
                    paths.push(final_path(&folder.unwrap(), VOLUME_NAME_DOS));
                }
                Err(_) => refused += 1,
            }
            for parent in [&data, &moved] {
                let _ = fs::remove_dir(parent.join("in"));
            }
        }
        done.store(true, Ordering::SeqCst);
    });
    let turned = turned.into_inner();
    println!("{} opened, {refused} refused, {turned} turned", paths.len());
    for path in paths {
        let path = path.unwrap();
        let above = PathBuf::from(plain(path.parent().unwrap()));
        assert!([&data, &moved].contains(&&above), "{}", path.display());
    }
    assert_eq!(count(&target), 0);
}
