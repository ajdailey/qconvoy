use std::fs;
use std::process::Command;

use super::*;
use crate::service::windows_path::tests::{Dir, junction, short_name};

fn cmd(args: &[&str]) {
    let out = Command::new("cmd").args(["/d", "/c"]).args(args).output();
    let out = out.unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
}

/// What [`own`] answers for `dir`: the folders of the service itself, another
/// folder, or the words of a refusal.
#[track_caller]
fn assert_own(dir: &Path, root: &Path, expected: Result<bool, &str>) {
    let shown = dir.display();
    match (own(dir, root), expected) {
        (Ok(got), Ok(expected)) => assert_eq!(got, expected, "{shown}"),
        (Err(e), Err(words)) => {
            assert_eq!(e.kind(), io::ErrorKind::InvalidInput, "{shown}: {e}");
            assert!(e.to_string().contains(words), "{shown}: {e}");
        }
        (got, _) => panic!("{shown}: {got:?}"),
    }
}

const SERVICE: &str = "is the service's folder";
const DRIVE: &str = "is the root of a drive";

#[test]
fn the_settings_folder_and_the_ones_in_it_and_above_it_are_refused_in_every_spelling() {
    let dir = Dir::new("place");
    let root = dir.at(r"Above Folder\Mock Settings");
    let share = |path: &Path| {
        let text = path.display().to_string().replacen(':', "$", 1);
        PathBuf::from(format!(r"\\localhost\{text}"))
    };
    // Before the first installation the folder is missing.
    for made in [false, true] {
        if made {
            fs::create_dir_all(root.join("sub")).unwrap();
            fs::create_dir(root.join("landing")).unwrap();
        }
        let text = root.display().to_string();
        for spelling in [
            root.clone(),
            PathBuf::from(text.to_uppercase()),
            PathBuf::from(text.to_lowercase()),
            PathBuf::from(format!(r"{text}\")),
            PathBuf::from(format!(r"{text}.")),
            PathBuf::from(format!(r"\\?\{text}")),
            dir.at(r"Above Folder\other\..\Mock Settings\.\"),
        ] {
            assert_own(&spelling, &root, Err(SERVICE));
            for below in ["sub", "new", r"sub\new", r"landing\in", "service-change"] {
                assert_own(&spelling.join(below), &root, Err(SERVICE));
            }
            for own in ["landing", "Landing", "landing.staging"] {
                assert_own(&spelling.join(own), &root, Ok(true));
            }
        }
        assert_own(&dir.at("Above Folder"), &root, Err(SERVICE));
        assert_own(&dir.at("ABOVE FOLDER"), &root, Err(SERVICE));
        assert_own(&dir.0, &root, Err(SERVICE));
        for other in [
            dir.at("other"),
            dir.at(r"Above Folder\other"),
            dir.at(r"Above Folder\Mock Settings2"),
            dir.at(r"other\Mock Settings\new"),
        ] {
            assert_own(&other, &root, Ok(false));
        }
    }

    // The same path when the volume has no 8.3 names.
    let short = short_name(&root);
    println!("8.3 name {}", short.display());
    for spelling in [short, share(&root)] {
        if spelling.exists() {
            assert_own(&spelling, &root, Err(SERVICE));
            assert_own(&spelling.join("sub"), &root, Err(SERVICE));
            assert_own(&spelling.join("new"), &root, Err(SERVICE));
            assert_own(&spelling.join("landing"), &root, Ok(true));
            assert_own(spelling.parent().unwrap(), &root, Err(SERVICE));
        } else {
            println!("{} does not open", spelling.display());
        }
    }

    for (link, target) in [
        ("to root", root.clone()),
        ("to sub", root.join("sub")),
        ("to above", dir.at("Above Folder")),
    ] {
        junction(&dir.at(link), &target);
        assert_own(&dir.at(link), &root, Err(SERVICE));
    }
    assert_own(&dir.at(r"to root\new"), &root, Err(SERVICE));
    assert_own(&dir.at(r"to above\new"), &root, Ok(false));
}

#[test]
fn the_root_of_a_drive_is_refused_and_a_folder_on_it_is_not() {
    let dir = Dir::new("drive");
    let root = dir.at("settings");
    fs::create_dir(&root).unwrap();
    let drive = dir.0.ancestors().last().unwrap();
    let text = drive.display().to_string();
    for spelling in [
        text.clone(),
        text.to_lowercase(),
        format!(r"\\?\{text}"),
        format!(r"{text}mock\.."),
        format!(r"\\localhost\{}", text.replacen(':', "$", 1)),
    ] {
        if Path::new(&spelling).exists() {
            assert_own(Path::new(&spelling), &root, Err(DRIVE));
        } else {
            println!("{spelling} does not open");
        }
    }
    assert_own(&drive.join("qconvoy-place-missing"), &root, Ok(false));

    // A drive that stands for a folder is that folder.
    let (to_root, to_other) = (r"R:\", r"S:\");
    fs::create_dir(dir.at("other")).unwrap();
    cmd(&["subst", "R:", &root.display().to_string()]);
    cmd(&["subst", "S:", &dir.at("other").display().to_string()]);
    let got = [to_root, to_other].map(|drive| own(Path::new(drive), &root).map_err(|e| e.kind()));
    cmd(&["subst", "R:", "/D"]);
    cmd(&["subst", "S:", "/D"]);
    assert_eq!(got, [Err(io::ErrorKind::InvalidInput), Ok(false)]);
}
