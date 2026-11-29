//! Exit codes and messages of the `qconvoy` binary for key, usage, save,
//! log and receiver failures; `--debug` logging; `--` and
//! `--max-file-size` end to end.

mod common;

use std::process::Output;
use std::time::Duration;

use common::*;

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// A path under a regular file, so creating it fails on every platform.
#[allow(clippy::expect_used, reason = "a failure here fails the test")]
fn blocked(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let plain = dir.join("plain");
    std::fs::write(&plain, b"").expect("write");
    plain.join(name)
}

#[test]
fn receive_save_writes_the_options_before_the_key_is_read() {
    let _watchdog = watchdog("receive_save_writes_the_options_before_the_key_is_read");
    let dir = TempDir::new("rx-save");
    let settings = dir.path().join("settings");
    std::fs::create_dir_all(&settings).expect("mkdir");
    let out = qconvoy(dir.path())
        .args(["receive", "--save", "--listen", "127.0.0.1:0"])
        .args(["--max-file-size", "10", "--sessions", "3", "--landing"])
        .arg(settings.join("in"))
        .arg("--key-file")
        .arg(settings.join("missing.key"))
        .output()
        .expect("run qconvoy");
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    assert!(stderr(&out).contains("missing.key"), "{}", stderr(&out));
    let text = std::fs::read_to_string(settings.join("qconvoy.toml")).expect("saved");
    for line in [
        "address = \"127.0.0.1:0\"",
        "landing_dir = \"in\"",
        "max_file_size = 10",
        "sessions = 3",
        "key_file = \"missing.key\"",
    ] {
        assert!(text.contains(line), "{line} in {text}");
    }
}

#[test]
fn a_key_that_cannot_be_read_exits_with_3() {
    let _watchdog = watchdog("a_key_that_cannot_be_read_exits_with_3");
    let dir = TempDir::new("no-key");
    let out = qconvoy(dir.path())
        .args(["send", "--peer", "127.0.0.1:9", "--key-file"])
        .arg(dir.path().join("missing.key"))
        .arg(dir.path())
        .output()
        .expect("run qconvoy");
    assert_eq!(out.status.code(), Some(3), "{out:?}");
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let out = qconvoy(dir.path())
            .arg("fingerprint")
            .env("QCONVOY_KEY", std::ffi::OsStr::from_bytes(b"\xff"))
            .output()
            .expect("run qconvoy");
        assert_eq!(out.status.code(), Some(3), "{out:?}");
        assert!(stderr(&out).contains("QCONVOY_KEY is not UTF-8"), "{out:?}");
    }
}

#[test]
fn option_misuse_exits_with_2_and_names_the_option() {
    let _watchdog = watchdog("option_misuse_exits_with_2_and_names_the_option");
    let dir = TempDir::new("misuse");
    let key = key_file(dir.path());
    let cases: [(&[&str], &str); 3] = [
        (
            &["send", "--peer", "h", "--sessions", "0", "x"],
            "--sessions must be 1 to 16",
        ),
        (
            &["send", "--peer", "h", "--watch", "w", "x"],
            "send takes files and folders, or --watch <dir>",
        ),
        (
            &["receive", "--landing", "in", "--sessions", "0"],
            "--sessions must be at least 1",
        ),
    ];
    for (args, message) in cases {
        let out = qconvoy(dir.path())
            .args(args)
            .arg("--key-file")
            .arg(&key)
            .output()
            .expect("run qconvoy");
        assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
        assert!(stderr(&out).contains(message), "{args:?}: {}", stderr(&out));
    }
}

#[test]
fn an_unusable_log_config_or_landing_path_is_reported() {
    let _watchdog = watchdog("an_unusable_log_config_or_landing_path_is_reported");
    let dir = TempDir::new("paths");
    let key = key_file(dir.path());
    let out = qconvoy(dir.path())
        .arg("--log")
        .arg(blocked(dir.path(), "q.log"))
        .args(["fingerprint", "--key-file"])
        .arg(&key)
        .output()
        .expect("run qconvoy");
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(
        stderr(&out).starts_with("qconvoy: log: "),
        "{}",
        stderr(&out)
    );

    let out = qconvoy(dir.path())
        .arg("--config")
        .arg(blocked(dir.path(), "qconvoy.toml"))
        .args(["send", "--save", "--peer", "127.0.0.1:9", "--key-file"])
        .arg(&key)
        .arg(&key)
        .output()
        .expect("run qconvoy");
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(stderr(&out).contains("save "), "{}", stderr(&out));

    let out = qconvoy(dir.path())
        .args(["receive", "--listen", "127.0.0.1:0", "--landing"])
        .arg(blocked(dir.path(), "in"))
        .arg("--key-file")
        .arg(&key)
        .output()
        .expect("run qconvoy");
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(stderr(&out).contains("receive: "), "{}", stderr(&out));
}

#[test]
fn debug_without_log_writes_to_the_settings_logs_folder() {
    let _watchdog = watchdog("debug_without_log_writes_to_the_settings_logs_folder");
    let dir = TempDir::new("debug");
    let out = qconvoy(dir.path())
        .args(["--debug", "fingerprint"])
        .env("QCONVOY_KEY", KEY.trim())
        .output()
        .expect("run qconvoy");
    assert!(out.status.success(), "{out:?}");
    let logs = dir.path().join("settings").join("logs");
    let files: Vec<_> = std::fs::read_dir(&logs)
        .expect("logs folder")
        .map(|e| e.expect("entry").path())
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    let name = files[0].file_name().unwrap().to_string_lossy().into_owned();
    assert!(
        name.starts_with("qconvoy-") && name.ends_with(".log"),
        "{name}"
    );
    let text = std::fs::read_to_string(&files[0]).expect("log");
    assert!(
        text.contains("key from environment variable QCONVOY_KEY"),
        "{text}"
    );
}

#[test]
fn a_file_over_the_limit_fails_and_a_dash_name_after_double_dash_lands() {
    let _watchdog = watchdog("a_file_over_the_limit_fails_and_a_dash_name_after_double_dash_lands");
    let dir = TempDir::new("limit");
    let src = dir.path().join("src");
    std::fs::create_dir_all(&src).expect("mkdir");
    std::fs::write(src.join("-a.txt"), b"ab").expect("write");
    std::fs::write(src.join("big.txt"), b"0123456789").expect("write");
    let (mut rx, addr) = receiver(dir.path(), |c| {
        c.args(["--max-file-size", "4"]);
    });
    let out = qconvoy(dir.path())
        .current_dir(&src)
        .args(["send", "--peer", &addr, "--key-file"])
        .arg(dir.path().join("k.key"))
        .args(["--", "-a.txt", "big.txt"])
        .output()
        .expect("run qconvoy");
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("as -a.txt"), "{stdout}");
    let failed = stdout
        .lines()
        .find(|l| l.starts_with("failed "))
        .unwrap_or_else(|| panic!("no failed line: {stdout}"));
    assert!(
        failed.contains("big.txt") && failed.contains("refused TOO_LARGE"),
        "{failed}"
    );
    let line = rx.wait_line("received -a.txt", Duration::from_secs(10));
    assert!(line.contains("(2 bytes) from 127.0.0.1:"), "{line}");
    assert!(!dir.path().join("in").join("big.txt").exists());
    // The ordered shutdown on SIGTERM exits 0 after transfers.
    #[cfg(unix)]
    {
        qconvoy_sys::stop::request_stop(rx.child.id(), qconvoy_sys::stop::StopEvent::Terminate)
            .expect("signal");
        assert_eq!(rx.wait_exit(Duration::from_secs(20)).code(), Some(0));
    }
}
