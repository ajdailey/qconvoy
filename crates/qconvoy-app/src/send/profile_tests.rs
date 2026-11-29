//! Controller tests of the profile commands through the Send controller:
//! save, rename, delete, export, import and the full-list refusal.

use qconvoy_core::escape;
use qconvoy_proto::key::Psk;

use super::tests::{Rig, bare_with, rig};
use crate::enablement::Reason;
use crate::fields::SendFields;
use crate::keymap::{CommandId, Program};
use crate::profiles::{MAX_PROFILES, ProfileId};
use crate::testkit::FakeEngine;
use crate::view::{Answer, Ask, FileKind};

fn last(r: &Rig) -> Ask {
    r.c.view().rec.asks.last().expect("a dialog").1.clone()
}

fn answer(r: &mut Rig, a: Answer) {
    let id = r.c.view().rec.last_ask();
    r.c.answer(id, a);
}

fn names(r: &Rig) -> Vec<String> {
    r.c.view().rec.profiles.0.clone()
}

fn stored(r: &Rig) -> String {
    std::fs::read_to_string(crate::profiles::path(&r.c.base.settings, Program::Send)).unwrap()
}

fn state(r: &Rig, id: CommandId) -> crate::enablement::Enabled {
    r.c.view().rec.commands[&id].0
}

#[test]
fn save_rename_and_delete_change_the_stored_list() {
    let mut r = rig(false);
    assert_eq!(state(&r, CommandId::RenameProfile), Err(Reason::NoProfile));
    r.c.command(CommandId::SaveProfile);
    assert!(
        matches!(last(&r), Ask::Text { initial, .. } if initial.is_empty()),
        "Save Profile with none selected asks for a name"
    );
    answer(&mut r, Answer::Text("Office".into()));
    r.c.set_host("other.example.test");
    let asks = r.c.view().rec.asks.len();
    r.c.command(CommandId::SaveProfile);
    assert_eq!(
        r.c.view().rec.asks.len(),
        asks,
        "no dialog for a selected profile"
    );
    r.settle();
    assert!(stored(&r).contains("other.example.test"), "{}", stored(&r));

    r.c.command(CommandId::RenameProfile);
    assert!(matches!(last(&r), Ask::Text { initial, .. } if initial == "Office"));
    answer(&mut r, Answer::Text("Home".into()));
    assert_eq!(names(&r), ["Home"]);
    r.c.command(CommandId::RenameProfile);
    answer(&mut r, Answer::Text("  ".into()));
    assert_eq!(r.c.view().rec.status, "A profile needs a name");
    assert_eq!(names(&r), ["Home"]);

    r.c.command(CommandId::DeleteProfile);
    assert!(matches!(last(&r), Ask::Confirm { text, .. } if text == "Delete the profile Home?"));
    answer(&mut r, Answer::Canceled);
    assert_eq!(names(&r), ["Home"], "No keeps the profile");
    r.c.command(CommandId::DeleteProfile);
    answer(&mut r, Answer::Yes);
    assert!(names(&r).is_empty());
    assert_eq!(state(&r, CommandId::DeleteProfile), Err(Reason::NoProfile));
    r.settle();
    assert!(!stored(&r).contains("Home"), "{}", stored(&r));
}

#[test]
fn export_then_import_adds_a_profile_once_and_refuses_a_bad_file() {
    let mut r = rig(false);
    r.c.command(CommandId::SaveProfileAs);
    answer(&mut r, Answer::Text("Office".into()));
    r.c.command(CommandId::ExportProfile);
    assert!(matches!(last(&r), Ask::Save(FileKind::Profile)));
    let file = r.dir.path().join("office.toml");
    answer(&mut r, Answer::Path(file.clone()));
    r.settle();
    let shown = escape::path(&file);
    assert_eq!(
        r.c.view().rec.status,
        format!("Profile exported to {shown}")
    );
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("Office"), "{text}");
    let key = Psk::from_bytes([7; 32]).to_key_text();
    assert!(!text.contains(key.as_str()), "an export holds no key text");

    r.c.command(CommandId::ImportProfile);
    assert!(matches!(last(&r), Ask::Open(FileKind::Profile)));
    answer(&mut r, Answer::Path(file.clone()));
    r.settle();
    assert_eq!(
        r.c.view().rec.status,
        "Profile Office is already in the list"
    );

    r.c.command(CommandId::DeleteProfile);
    answer(&mut r, Answer::Yes);
    r.c.command(CommandId::ImportProfile);
    answer(&mut r, Answer::Path(file));
    r.settle();
    assert_eq!(r.c.view().rec.status, "Profile Office imported");
    assert_eq!(names(&r), ["Office"]);
    assert!(stored(&r).contains("Office"));

    let junk = r.dir.path().join("junk.toml");
    std::fs::write(&junk, "version = 1\n").unwrap();
    r.c.command(CommandId::ImportProfile);
    answer(&mut r, Answer::Path(junk.clone()));
    r.settle();
    let status = r.c.view().rec.status.clone();
    assert!(status.starts_with(&escape::path(&junk)), "{status}");
    assert_eq!(names(&r), ["Office"]);

    // The parent is a file, so the write fails on every platform.
    let missing = r.dir.path().join("junk.toml").join("x.toml");
    // An imported profile is not selected; Manage Profiles names it.
    r.c.manage_profile(0, CommandId::ExportProfile);
    answer(&mut r, Answer::Path(missing.clone()));
    r.settle();
    let status = r.c.view().rec.status.clone();
    assert!(status.starts_with(&escape::path(&missing)), "{status}");
}

#[test]
fn a_full_list_refuses_save_as_and_an_import_from_manage_profiles() {
    let mut r = bare_with(FakeEngine::new(false), |s| {
        for n in 0..MAX_PROFILES {
            let id = ProfileId::fresh().unwrap();
            s.profiles
                .add(id, &format!("p{n}"), SendFields::default())
                .unwrap();
        }
    });
    r.settle();
    assert_eq!(
        state(&r, CommandId::SaveProfileAs),
        Err(Reason::ProfilesFull)
    );
    assert_eq!(
        state(&r, CommandId::ImportProfile),
        Err(Reason::ProfilesFull)
    );
    let asks = r.c.view().rec.asks.len();
    r.c.command(CommandId::ImportProfile);
    assert_eq!(
        r.c.view().rec.asks.len(),
        asks,
        "a disabled command opens nothing"
    );

    assert_eq!(
        r.c.manage_state(CommandId::ImportProfile, Some(0)),
        Err(Reason::ProfilesFull)
    );
    r.c.manage_profile(0, CommandId::ImportProfile);
    assert_eq!(
        r.c.view().rec.asks.len(),
        asks,
        "a disabled Manage Profiles button opens nothing"
    );
    assert!(!r.c.base.busy(), "no import worker starts");
}

#[test]
fn manage_profiles_acts_on_the_listed_profile_not_the_selected_one() {
    let mut r = rig(false);
    for name in ["A", "B"] {
        r.c.command(CommandId::SaveProfileAs);
        answer(&mut r, Answer::Text(name.into()));
    }
    assert_eq!(
        r.c.view().rec.profiles,
        (vec!["A".into(), "B".into()], Some(1))
    );
    r.c.manage_profile(0, CommandId::RenameProfile);
    assert!(matches!(last(&r), Ask::Text { initial, .. } if initial == "A"));
    answer(&mut r, Answer::Text("B".into()));
    assert_eq!(r.c.view().rec.status, "Another profile has that name");
    r.c.manage_profile(0, CommandId::DeleteProfile);
    answer(&mut r, Answer::Yes);
    assert_eq!(r.c.view().rec.profiles, (vec!["B".into()], Some(0)));
    assert_eq!(
        r.c.manage_state(CommandId::DeleteProfile, Some(5)),
        Err(Reason::NoProfile)
    );
    assert_eq!(r.c.manage_state(CommandId::RenameProfile, Some(0)), Ok(()));
    let asks = r.c.view().rec.asks.len();
    r.c.manage_profile(5, CommandId::DeleteProfile);
    assert_eq!(
        r.c.view().rec.asks.len(),
        asks,
        "no dialog for an index past the list"
    );
    r.settle();
}
