use super::*;
use crate::fields::SendFields;
use crate::testkit::{TempDir, settings};

fn fields(host: &str) -> SendFields {
    SendFields {
        host: host.into(),
        ..SendFields::default()
    }
}

fn id(n: u8) -> ProfileId {
    ProfileId::parse(&format!("{n:016x}")).unwrap()
}

#[test]
fn a_saved_list_loads_with_its_selection_and_relative_paths() {
    let dir = TempDir::new("prof");
    let s = settings(dir.path());
    let path = super::path(&s, Program::Send);
    let mut p = Profiles::<SendFields>::default();
    let key = dir.path().join("keys").join("peer.key");
    let f = SendFields {
        key_file: Some(key.clone()),
        ..fields("receiver.example.test")
    };
    p.add(id(1), "Office", f.clone()).unwrap();
    p.add(id(2), "Lab", fields("lab.example.test")).unwrap();
    p.select(&id(1)).unwrap();
    p.stored(&s).save(&path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("key_file = \"keys/peer.key\""), "{text}");
    let (loaded, warnings) = Profiles::<SendFields>::load(&path, &s);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(loaded, p);
    assert_eq!(loaded.selected().unwrap().fields.key_file, Some(key));
}

#[test]
fn bad_ids_repeats_bad_names_and_unknown_selection_are_dropped() {
    let dir = TempDir::new("prof");
    let s = settings(dir.path());
    let path = dir.path().join("p.toml");
    std::fs::write(
        &path,
        "version = 1\nselected = \"00000000000000ff\"\n\
         [[profile]]\nid = \"0000000000000001\"\nname = \"A\"\n\
         [[profile]]\nid = \"0000000000000001\"\nname = \"Again\"\n\
         [[profile]]\nid = \"NOT-AN-ID\"\nname = \"B\"\n\
         [[profile]]\nid = \"0000000000000003\"\nname = \"\"\n\
         [[profile]]\nid = \"0000000000000004\"\nname = \"D\"\nkey_file = \"../../etc/key\"\n",
    )
    .unwrap();
    let (p, warnings) = Profiles::<SendFields>::load(&path, &s);
    let names: Vec<_> = p.list().iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["A", "D"]);
    assert_eq!(p.selected(), None);
    assert_eq!(p.list()[1].fields.key_file, None);
    assert_eq!(warnings.len(), 4, "{warnings:?}");
    assert!(path.exists(), "a readable file with dropped entries stays");
}

#[test]
fn a_malformed_file_is_kept_aside() {
    let dir = TempDir::new("prof");
    let s = settings(dir.path());
    let path = dir.path().join("p.toml");
    std::fs::write(&path, "[[profile]\n").unwrap();
    let (p, warnings) = Profiles::<SendFields>::load(&path, &s);
    assert!(p.list().is_empty());
    assert_eq!(warnings.len(), 1);
    assert!(dir.path().join("p.toml.invalid").exists());
}

#[test]
fn the_cap_names_and_renames_are_enforced() {
    let mut p = Profiles::<SendFields>::default();
    for n in 0..MAX_PROFILES {
        p.add(ProfileId::fresh().unwrap(), &format!("p{n}"), fields("h"))
            .unwrap();
    }
    assert_eq!(p.add(id(1), "more", fields("h")), Err(ProfileError::Full));
    let mut p = Profiles::<SendFields>::default();
    p.add(id(1), " One ", fields("h")).unwrap();
    assert_eq!(p.list()[0].name, "One");
    assert_eq!(
        p.add(id(2), "one", fields("h")),
        Err(ProfileError::NameTaken)
    );
    assert_eq!(
        p.add(id(2), "  ", fields("h")),
        Err(ProfileError::NameEmpty)
    );
    assert_eq!(
        p.add(id(2), "a\nb", fields("h")),
        Err(ProfileError::NameInvalid)
    );
    assert_eq!(
        p.add(id(2), &"x".repeat(MAX_NAME + 1), fields("h")),
        Err(ProfileError::NameInvalid)
    );
    // Escaped in a log, as part of a name accepted.
    p.add(id(3), "\u{2764}\u{fe0f}", fields("h")).unwrap();
    assert_eq!(p.list()[1].name, "\u{2764}\u{fe0f}");
    p.delete(&id(3)).unwrap();
    p.add(id(2), "Two", fields("h")).unwrap();
    assert_eq!(p.rename(&id(2), "ONE"), Err(ProfileError::NameTaken));
    p.rename(&id(1), "one").unwrap();
    p.delete(&id(2)).unwrap();
    assert_eq!(p.selected(), None);
    assert_eq!(p.delete(&id(2)), Err(ProfileError::Unknown));
}

#[test]
fn export_then_import_adds_new_ids_only() {
    let dir = TempDir::new("prof");
    let s = settings(dir.path());
    let mut p = Profiles::<SendFields>::default();
    let key = dir.path().join("peer.key");
    let f = SendFields {
        key_file: Some(key.clone()),
        ..fields("h")
    };
    p.add(id(1), "Office", f).unwrap();
    let file = dir.path().join("office.qconvoy-profile");
    exported(&p.list()[0], &s).save(&file).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    // TOML writes a Windows path as a literal string, unescaped.
    let shown = key.to_string_lossy();
    assert!(
        text.contains(&*shown) || text.contains(&shown.replace('\\', "\\\\")),
        "absolute: {text}"
    );
    let (back, warnings): (Profile<SendFields>, _) = read_export(&file, &s).unwrap();
    assert!(warnings.is_empty());
    assert_eq!(p.import(back.clone()), Ok(false), "a present id is skipped");
    let mut other = Profiles::<SendFields>::default();
    other.add(id(9), "Office", fields("x")).unwrap();
    assert_eq!(other.import(back), Ok(true));
    assert_eq!(other.list()[1].name, "Office (2)");
    assert_eq!(other.list()[1].fields.key_file, Some(key));
}

#[test]
fn an_export_file_must_hold_one_valid_profile() {
    let dir = TempDir::new("prof");
    let s = settings(dir.path());
    let file = dir.path().join("x");
    for body in [
        "version = 1\n".to_string(),
        "version = 1\n[[profile]]\nid = \"0000000000000001\"\nname = \"a\"\n[[profile]]\nid = \"0000000000000002\"\nname = \"b\"\n".to_string(),
        "version = 2\n[[profile]]\nid = \"0000000000000001\"\nname = \"a\"\n".to_string(),
        "#".repeat(1024 * 1024 + 1),
    ] {
        std::fs::write(&file, &body).unwrap();
        assert!(read_export::<SendFields>(&file, &s).is_err());
        assert!(file.exists(), "a refused import file is left alone");
    }
}
