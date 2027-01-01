use std::fs;
use std::process::Command;

use super::*;
use crate::service::windows::{Windows, write_file};
use crate::service::windows_path::tests::{Dir, junction, short_name};
use crate::service::{Host, Paths};
use crate::windows_acl;

fn cmd(args: &[&str]) {
    let out = Command::new("cmd").args(["/d", "/c"]).args(args).output();
    let out = out.unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
}

/// What [`own`] answers for `dir`: true in the settings folder, false elsewhere,
/// or the words of a refusal.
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
const NAME: &str = "has the name of a file or folder of the service";
const DRIVE: &str = "is the root of a drive";

#[test]
fn the_settings_folder_the_ones_above_it_and_the_names_of_the_service_are_refused_in_every_spelling()
 {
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
            for below in [
                "receive.key",
                "QConvoy.toml",
                "qconvoy.log.1",
                "service-change",
                r"Service-Change\in",
                r"landing\in",
                r"landing.staging\in",
                "landing.staging.staging",
                "service-change::$INDEX_ALLOCATION",
                r"new\in:mock",
            ] {
                assert_own(&spelling.join(below), &root, Err(NAME));
            }
            for own in [
                "landing",
                "Landing",
                "landing.staging",
                "sub",
                "new",
                r"sub\new",
                "new.staging",
            ] {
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
            assert_own(&spelling.join("receive.key"), &root, Err(NAME));
            for own in ["sub", "new", "landing"] {
                assert_own(&spelling.join(own), &root, Ok(true));
            }
            assert_own(spelling.parent().unwrap(), &root, Err(SERVICE));
        } else {
            println!("{} does not open", spelling.display());
        }
    }

    fs::create_dir(root.join("service-change")).unwrap();
    for (link, target, expected) in [
        ("to root", root.clone(), Err(SERVICE)),
        ("to saved", root.join("service-change"), Err(NAME)),
        ("to sub", root.join("sub"), Ok(true)),
        ("to above", dir.at("Above Folder"), Err(SERVICE)),
    ] {
        junction(&dir.at(link), &target);
        assert_own(&dir.at(link), &root, expected);
    }
    assert_own(&dir.at(r"to root\new"), &root, Ok(true));
    assert_own(&dir.at(r"to root\receive.key"), &root, Err(NAME));
    assert_own(&dir.at(r"to above\new"), &root, Ok(false));
}

/// A new field of [`Paths`] does not compile here until it has its name.
#[test]
fn every_path_of_the_service_has_one_of_its_names() {
    let Paths {
        settings_dir,
        key_file,
        export_file,
        default_landing,
        log_file,
        saved_dir,
    } = Windows.paths().unwrap();
    for path in [key_file, export_file, default_landing, log_file, saved_dir] {
        assert_eq!(path.parent(), Some(settings_dir.as_path()));
        let name = path.file_name().unwrap().to_string_lossy();
        assert!(names::is_own(&name), "{name}");
    }
}

#[test]
fn a_folder_with_settings_or_a_staging_folder_is_no_landing_folder() {
    let dir = Dir::new("holds");
    let root = dir.at("settings");
    fs::create_dir_all(root.join("sub")).unwrap();
    let refusal = |landing: &str| {
        let landing = root.join(landing);
        let checked = check(&landing, &beside(&landing), &root);
        checked.map_err(|e| e.to_string()).err().unwrap_or_default()
    };
    for landing in ["landing", "sub", "new", r"sub\new", "staging"] {
        assert_eq!(refusal(landing), "", "{landing}");
    }
    for landing in [
        "landing.staging",
        "sub.staging",
        "New.Staging",
        r"sub.staging\records",
        r"sub\new.staging",
    ] {
        assert!(
            refusal(landing).contains("is a staging folder"),
            "{landing}"
        );
    }

    let key = root.join("sub").join("Receive.Key");
    write_file(&key, b"mock", "D:P(A;;FA;;;BA)").unwrap();
    // The file of another account landed there.
    let user = windows_acl::account_sid(&std::env::var("USERNAME").unwrap()).unwrap();
    windows_acl::apply(&key, &format!("O:{user}D:P(A;;FA;;;BA)(A;;FA;;;{user})")).unwrap();
    assert_eq!(refusal("sub"), "");
    // Only an elevated administrator can make the group the owner.
    if windows_acl::apply(&key, "O:BAD:P(A;;FA;;;BA)").is_ok() {
        let why = refusal("sub");
        assert!(
            why.contains("holds the settings or key file receive.key"),
            "{why}"
        );
        assert_eq!(refusal(r"sub\new"), "");
    }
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
