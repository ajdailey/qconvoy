//! Exit codes and messages of the `qconvoy` binary for key, usage, save,
//! log and receiver failures; `send --save` alone; `--debug` logging; `--` and
//! `--max-file-size` end to end; a missing path and `--watch` errors; a
//! malformed configuration file.

mod common;

use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;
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
        .args(["--max-file-size", "10", "--sessions", "3"])
        .args(["--allow", "192.0.2.0/24", "--landing"])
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
        "allow = [\"192.0.2.0/24\"]",
    ] {
        assert!(text.contains(line), "{line} in {text}");
    }
}

#[test]
fn send_save_alone_writes_the_options_and_sends_nothing() {
    let _watchdog = watchdog("send_save_alone_writes_the_options_and_sends_nothing");
    let dir = TempDir::new("tx-save");
    let settings = dir.path().join("settings");
    std::fs::create_dir_all(&settings).expect("mkdir");
    // Nothing listens on port 9, and the key file does not exist: exit 0
    // shows neither was used.
    let out = qconvoy(dir.path())
        .args(["send", "--save", "--peer", "127.0.0.1:9", "--sessions", "3"])
        .arg("--key-file")
        .arg(settings.join("missing.key"))
        .output()
        .expect("run qconvoy");
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let text = std::fs::read_to_string(settings.join("qconvoy.toml")).expect("saved");
    for line in [
        "peer = \"127.0.0.1:9\"",
        "sessions = 3",
        "key_file = \"missing.key\"",
    ] {
        assert!(text.contains(line), "{line} in {text}");
    }

    let out = qconvoy(dir.path())
        .args(["send", "--save", "--sessions", "99"])
        .output()
        .expect("run qconvoy");
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(stderr(&out).contains("--sessions"), "{}", stderr(&out));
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
    let cases: [(&[&str], &str); 4] = [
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
        (
            &["receive", "--landing", "in", "--allow", "192.0.2.0/33"],
            "--allow 192.0.2.0/33: the prefix length is over 32",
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

/// Runs `receive` over the settings in `dir`, which it is expected to refuse.
fn refused_receive(dir: &TempDir, key: &Path, extra: &[&str]) -> String {
    let out = qconvoy(dir.path())
        .args(["receive", "--listen", "127.0.0.1:0", "--landing"])
        .arg(dir.path().join("in"))
        .arg("--key-file")
        .arg(key)
        .args(extra)
        .output()
        .unwrap_or_else(|e| panic!("run qconvoy: {e}"));
    assert_eq!(out.status.code(), Some(2), "{extra:?}: {out:?}");
    assert!(
        !dir.path().join("in").exists(),
        "the receiver did not start"
    );
    stderr(&out)
}

#[test]
fn a_config_file_receive_refuses_stays_in_place_for_every_command() {
    let _watchdog = watchdog("a_config_file_receive_refuses_stays_in_place_for_every_command");
    let dir = TempDir::new("bad-config");
    let key = key_file(dir.path());
    let settings = dir.path().join("settings");
    std::fs::create_dir_all(&settings).expect("mkdir");
    let file = settings.join("qconvoy.toml");
    // The warning `fingerprint` logs; none for a setting it does not know.
    for (content, why, warned) in [
        ("[receive\n", "is malformed", true),
        (
            "[receive]\nallow = [\"192.0.2.1\"]\nsessions = \"four\"\n",
            "is malformed",
            true,
        ),
        (
            "[receive]\nallow = [\"192.0.2.0/24\", \"192.0.2.300\"]\n",
            "allow 192.0.2.300: not an IP address",
            true,
        ),
        (
            "[receive]\nallow = [\"::ffff:192.0.2.0/24\"]\n",
            "covers every IPv4 address",
            true,
        ),
        (
            "[receive]\nallow = [\"192.0.2.7/24\"]\n",
            "allow 192.0.2.7/24: the address has bits set after the prefix length",
            true,
        ),
        (
            "[receive]\nalow = [\"192.0.2.1\"]\n",
            "unknown setting alow in [receive]",
            false,
        ),
        (
            "allow = [\"192.0.2.1\"]\n[receive]\n",
            "unknown setting allow outside a section",
            false,
        ),
        (
            "[send]\nallow = [\"192.0.2.1\"]\n",
            "unknown setting allow in [send]",
            false,
        ),
    ] {
        std::fs::write(&file, content).expect("write");
        let e = refused_receive(&dir, &key, &[]);
        assert!(
            e.contains(why) && e.contains("qconvoy.toml"),
            "{content}: {e}"
        );

        let out = qconvoy(dir.path())
            .args(["fingerprint", "--key-file"])
            .arg(&key)
            .output()
            .expect("run qconvoy");
        assert_eq!(out.status.code(), Some(0), "{content}: {out:?}");
        assert_eq!(stderr(&out).contains(why), warned, "{}", stderr(&out));

        let out = qconvoy(dir.path())
            .args(["send", "--save", "--peer", "127.0.0.1:9"])
            .output()
            .expect("run qconvoy");
        assert_eq!(out.status.code(), Some(1), "{content}: {out:?}");
        let e = stderr(&out);
        assert!(e.contains(why) && e.contains("is unchanged"), "{e}");

        assert_eq!(std::fs::read_to_string(&file).expect("kept"), content);
        let names: Vec<_> = std::fs::read_dir(&settings)
            .expect("settings folder")
            .map(|e| e.expect("entry").file_name())
            .collect();
        assert_eq!(names, ["qconvoy.toml"], "{content}");
        refused_receive(&dir, &key, &[]);
    }

    // The reason also goes to the log file the configuration names, which is
    // where the service's operator reads it.
    std::fs::write(
        &file,
        "[receive]\nalow = [\"192.0.2.1\"]\n[log]\nfile = \"mock.log\"\n",
    )
    .expect("write");
    refused_receive(&dir, &key, &[]);
    let log = std::fs::read_to_string(settings.join("mock.log")).expect("log");
    assert!(log.contains("unknown setting alow in [receive]"), "{log}");
}

#[test]
fn an_allow_option_without_an_address_or_over_every_ipv4_starts_no_receiver() {
    let _watchdog =
        watchdog("an_allow_option_without_an_address_or_over_every_ipv4_starts_no_receiver");
    let dir = TempDir::new("empty-allow");
    let key = key_file(dir.path());
    let settings = dir.path().join("settings");
    std::fs::create_dir_all(&settings).expect("mkdir");
    let file = settings.join("qconvoy.toml");
    let content = "[receive]\nallow = [\"192.0.2.1\"]\n";
    std::fs::write(&file, content).expect("write");
    for (extra, why) in [
        (
            &["--allow", ""][..],
            "--allow needs an address or prefix; ::/0 allows any address",
        ),
        (&["--allow=", "--save"], "--allow needs an address"),
        (
            &["--allow", "::ffff:192.0.2.0/24"],
            "--allow ::ffff:192.0.2.0/24: the prefix covers every IPv4 address",
        ),
        (
            &["--allow", "::ffff:192.0.2.0/96"],
            "--allow ::ffff:192.0.2.0/96: the prefix covers every IPv4 address",
        ),
        (
            &["--allow", "192.0.2.7/24"],
            "for the network, give 192.0.2.0/24",
        ),
    ] {
        let e = refused_receive(&dir, &key, extra);
        assert!(e.contains(why), "{extra:?}: {e}");
    }
    assert_eq!(std::fs::read_to_string(&file).expect("kept"), content);

    // The documented way back to any address over the file's list.
    let (_rx, addr) = receiver(dir.path(), |c| {
        c.args(["--allow", "::/0"]);
    });
    let sent = dir.path().join("a.txt");
    std::fs::write(&sent, b"alpha").expect("write");
    let out = qconvoy(dir.path())
        .args(["send", "--peer", &addr, "--key-file"])
        .arg(&key)
        .arg(&sent)
        .output()
        .expect("run qconvoy");
    assert_eq!(out.status.code(), Some(0), "{out:?}");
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
    // The path once, then the peer's refusal; only the tail is matched,
    // since macOS shows the temp folder under /private.
    assert!(
        failed.contains("big.txt: 127.0.0.1:")
            && failed.matches("big.txt").count() == 1
            && failed.contains("refused: the file is larger than the receiver accepts (TOO_LARGE)"),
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

#[test]
fn a_missing_path_fails_the_run_while_the_other_file_lands() {
    let _watchdog = watchdog("a_missing_path_fails_the_run_while_the_other_file_lands");
    let dir = TempDir::new("missing");
    let file = dir.path().join("a.txt");
    std::fs::write(&file, b"alpha").expect("write");
    let (mut rx, addr) = receiver(dir.path(), |_| {});
    let out = qconvoy(dir.path())
        .args(["send", "--peer", &addr, "--key-file"])
        .arg(dir.path().join("k.key"))
        .arg(dir.path().join("absent.txt"))
        .arg(&file)
        .output()
        .expect("run qconvoy");
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let absent = qconvoy_core::escape::path(&dir.path().join("absent.txt"));
    assert!(
        stdout.lines().any(|l| {
            l.starts_with(&format!("failed {absent}: read metadata: "))
                && l.matches(absent.as_str()).count() == 1
        }),
        "{stdout}"
    );
    assert!(stdout.contains("as a.txt"), "{stdout}");
    rx.wait_line("received a.txt", Duration::from_secs(10));
}

/// Starts `send --watch <watched>` against `addr` with a log file.
#[cfg(unix)]
fn watcher(dir: &Path, addr: &str, watched: &Path) -> (Running, PathBuf) {
    let log = dir.join("watch.log");
    let mut cmd = qconvoy(dir);
    cmd.args(["send", "--peer", addr, "--key-file"])
        .arg(dir.join("k.key"))
        .arg("--log")
        .arg(&log)
        .arg("--watch")
        .arg(watched);
    (Running::spawn(cmd), log)
}

#[cfg(unix)]
#[test]
fn a_watch_skips_a_refused_file_and_warns_while_its_directory_is_missing() {
    use qconvoy_sys::stop::{StopEvent, request_stop};
    let _watchdog =
        watchdog("a_watch_skips_a_refused_file_and_warns_while_its_directory_is_missing");
    let dir = TempDir::new("watch-errors");
    let (_rx, addr) = receiver(dir.path(), |c| {
        c.args(["--max-file-size", "4"]);
    });
    let watched = dir.path().join("out");
    std::fs::create_dir_all(&watched).expect("mkdir");
    std::fs::write(watched.join("big.txt"), b"0123456789").expect("write");
    let (mut tx, _) = watcher(dir.path(), &addr, &watched);
    let failed = tx.wait_line("failed ", Duration::from_secs(20));
    assert!(
        failed.contains("refused: the file is larger than the receiver accepts (TOO_LARGE)"),
        "{failed}"
    );
    request_stop(tx.child.id(), StopEvent::Terminate).expect("signal");
    assert_eq!(tx.wait_exit(Duration::from_secs(20)).code(), Some(0));
    assert!(watched.join("big.txt").exists(), "a refused file is kept");

    let missing = dir.path().join("absent");
    let (mut tx, log) = watcher(dir.path(), &addr, &missing);
    let end = std::time::Instant::now() + Duration::from_secs(20);
    while !std::fs::read_to_string(&log).is_ok_and(|t| t.contains("WARN") && t.contains("absent")) {
        assert!(
            std::time::Instant::now() < end,
            "no WARN for the missing directory"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    request_stop(tx.child.id(), StopEvent::Terminate).expect("signal");
    assert_eq!(tx.wait_exit(Duration::from_secs(20)).code(), Some(0));
}
