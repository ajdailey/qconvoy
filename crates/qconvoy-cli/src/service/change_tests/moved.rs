//! `service install --moved-from`, as the Windows setup runs it.

use super::update::program;
use super::*;

#[test]
fn a_move_takes_the_steps_of_an_update_and_keeps_the_file() {
    let (dir, mut host) = installed("upd-move", vec![running(4)]);
    host.update = Some(program("/mock/qconvoy", None, "/other/qconvoy"));
    let a = ServiceArgs {
        moved_from: Some(PathBuf::from("/mock")),
        ..plain()
    };
    let lines = command(&a, None, Path::new("/other/qconvoy"), &host, FAST).unwrap();
    assert_eq!(
        lines[0],
        format!(
            "the service now runs /other/qconvoy ({}) instead of /mock/qconvoy",
            usage::VERSION
        )
    );
    assert!(steps(&host).contains(&"write_program".into()));
    assert_eq!(*host.committed.lock().unwrap(), TOML);
    drop(dir);

    let (_dir, host) = installed("upd-from", vec![running(4)]);
    let a = ServiceArgs {
        moved_from: Some(PathBuf::from("/mock2")),
        ..plain()
    };
    let Failure(_, text, ..) =
        command(&a, None, Path::new("/other/qconvoy"), &host, FAST).unwrap_err();
    assert!(text.contains("runs another qconvoy"), "{text}");
    assert_eq!(steps(&host), Vec::<String>::new());
}

/// The undo of a move that a crash cut short registers the old program.
#[test]
fn the_program_is_checked_again_after_an_undo() {
    for from in [None, Some(PathBuf::from("/mock"))] {
        let (_dir, mut host) = installed("upd-again", vec![running(4)]);
        host.pending = Some(Pending {
            held: true,
            active: false,
        });
        host.undoes_move = true;
        host.update = Some(program("/mock/qconvoy", None, "/mock/new/qconvoy"));
        let a = ServiceArgs {
            moved_from: from.clone(),
            ..plain()
        };
        let result = command(&a, None, exe(), &host, FAST);
        let ran = steps(&host);
        if from.is_some() {
            assert!(ran.contains(&"write_program".into()), "{result:?}");
            continue;
        }
        let Failure(_, text, lines, _) = result.unwrap_err();
        assert!(text.contains("runs another qconvoy"), "{text}");
        assert!(lines[0].contains("its old settings are back"), "{lines:?}");
        assert_eq!(ran, ["restore", "finish"]);
    }
}
