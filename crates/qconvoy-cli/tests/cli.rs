//! Command-line surface and end-to-end transfers through the `qconvoy` binary.

mod common;

use std::process::Command;
use std::time::Duration;

use common::*;

fn bare() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_qconvoy"));
    c.env_remove("QCONVOY_KEY");
    c
}

#[test]
fn version_prints_the_package_version() {
    let _watchdog = watchdog("version_prints_the_package_version");
    let out = bare().arg("--version").output().expect("run qconvoy");
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).expect("utf-8");
    assert_eq!(
        text.trim(),
        format!("qconvoy {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn help_lists_the_exit_codes_and_misuse_exits_with_2() {
    let _watchdog = watchdog("help_lists_the_exit_codes_and_misuse_exits_with_2");
    let out = bare().arg("--help").output().expect("run qconvoy");
    let help = String::from_utf8(out.stdout).expect("utf-8");
    for code in ["  0 ", "  1 ", "  2 ", "  3 ", "  4 ", "  5 "] {
        assert!(help.contains(code), "{code:?} missing from help");
    }
    for args in [&["--no-such-option"][..], &["send"], &["receive", "--key"]] {
        let out = bare().args(args).output().expect("run qconvoy");
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
}

#[test]
fn each_service_command_prints_its_own_help() {
    let _watchdog = watchdog("each_service_command_prints_its_own_help");
    for (action, first) in [
        ("install", "Installs the receiver as a system service"),
        ("remove", "Stops and removes the receive service"),
        ("run", "The Windows service process"),
    ] {
        let out = bare()
            .args(["service", action, "--help"])
            .output()
            .expect("run qconvoy");
        assert!(out.status.success(), "{action}: {out:?}");
        let text = String::from_utf8(out.stdout).expect("utf-8");
        assert!(text.starts_with(first), "{action}: {text}");
        assert!(
            text.contains(&format!("  qconvoy service {action}")),
            "{action}: {text}"
        );
        assert!(!text.contains("Exit codes:"), "{action}: {text}");
    }
}

// Never `service install` here: a test run as root or an elevated
// administrator would install a real service.
#[test]
fn service_run_from_a_console_and_service_misuse_exit_2() {
    let _watchdog = watchdog("service_run_from_a_console_and_service_misuse_exit_2");
    for args in [
        &["service", "run"][..],
        &["service"],
        &["service", "install"],
        &["service", "install", "--generate-key", "--key-file", "k"],
    ] {
        let out = bare().args(args).output().expect("run qconvoy");
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let text = String::from_utf8_lossy(&out.stderr);
        assert!(text.starts_with("qconvoy: "), "{args:?}: {text}");
    }
}

#[test]
fn keygen_writes_a_key_that_fingerprint_reads_from_the_environment() {
    let _watchdog = watchdog("keygen_writes_a_key_that_fingerprint_reads_from_the_environment");
    let dir = TempDir::new("keygen");
    let key = dir.path().join("new.key");
    let out = bare()
        .arg("keygen")
        .arg(&key)
        .output()
        .expect("run qconvoy");
    assert!(out.status.success(), "{out:?}");
    let said = String::from_utf8(out.stdout).expect("utf-8");
    let fingerprint = said
        .rsplit(' ')
        .next()
        .expect("fingerprint")
        .trim()
        .to_string();
    let again = bare()
        .arg("keygen")
        .arg(&key)
        .output()
        .expect("run qconvoy");
    assert_eq!(again.status.code(), Some(1), "an existing key file is kept");
    let text = std::fs::read_to_string(&key).expect("key text");
    let out = qconvoy(dir.path())
        .arg("fingerprint")
        .env("QCONVOY_KEY", text.trim())
        .output()
        .expect("run qconvoy");
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8(out.stdout).expect("utf-8").trim(),
        fingerprint
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&key).expect("stat").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn files_and_a_walked_folder_land_and_a_rerun_is_answered_as_landed() {
    let _watchdog = watchdog("files_and_a_walked_folder_land_and_a_rerun_is_answered_as_landed");
    let dir = TempDir::new("e2e");
    let src = dir.path().join("src");
    std::fs::create_dir_all(src.join("sub")).expect("mkdir");
    std::fs::write(src.join("a.txt"), b"alpha").expect("write");
    std::fs::write(src.join("sub").join("b.txt"), b"beta").expect("write");
    let big = dir.path().join("big.bin");
    let bytes: Vec<u8> = (0..200_000u32).map(|i| (i * 7 % 251) as u8).collect();
    std::fs::write(&big, &bytes).expect("write");
    let (mut rx, addr) = receiver(dir.path(), |_| {});
    let send = || {
        qconvoy(dir.path())
            .args(["send", "--peer", &addr, "--key-file"])
            .arg(dir.path().join("k.key"))
            .arg(&big)
            .arg(&src)
            .output()
            .expect("run qconvoy")
    };
    let out = send();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let stdout = String::from_utf8(out.stdout).expect("utf-8");
    assert_eq!(
        stdout.lines().filter(|l| l.starts_with("landed ")).count(),
        3,
        "{stdout}"
    );
    // A path prints as the platform writes it: one backslash on Windows.
    let shown = format!(
        "landed {} as b.txt",
        src.join("sub").join("b.txt").display()
    );
    assert!(stdout.lines().any(|l| l == shown), "{shown} in {stdout}");
    for name in ["a.txt", "b.txt"] {
        let line = rx.wait_line(&format!("received {name}"), Duration::from_secs(10));
        assert!(line.contains(" bytes) from 127.0.0.1:"), "{line}");
    }
    assert_eq!(
        std::fs::read(dir.path().join("in").join("big.bin")).expect("read"),
        bytes
    );
    // The outbox forgot the landed ids, so a second run offers new ones.
    let out = send();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(dir.path().join("in").join("a (1).txt").exists());
    drop(rx);
}

#[test]
fn save_writes_the_options_given_relative_to_the_settings_folder() {
    let _watchdog = watchdog("save_writes_the_options_given_relative_to_the_settings_folder");
    let dir = TempDir::new("save");
    let settings = dir.path().join("settings");
    std::fs::create_dir_all(&settings).expect("mkdir");
    let key = settings.join("send.key");
    std::fs::write(&key, KEY).expect("write");
    // Nothing listens on the peer; --retry-for 0 gives up at the first failure.
    let out = qconvoy(dir.path())
        .args([
            "send",
            "--save",
            "--retry-for",
            "0",
            "--peer",
            "127.0.0.1:9",
            "--key-file",
        ])
        .arg(&key)
        .arg(&key)
        .output()
        .expect("run qconvoy");
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let text = std::fs::read_to_string(settings.join("qconvoy.toml")).expect("saved");
    assert!(text.contains("key_file = \"send.key\""), "{text}");
    assert!(text.contains("peer = \"127.0.0.1:9\""), "{text}");
}

#[test]
fn a_watched_directory_sends_each_new_file_and_removes_it_once_landed() {
    let _watchdog = watchdog("a_watched_directory_sends_each_new_file_and_removes_it_once_landed");
    let dir = TempDir::new("watch");
    let out = dir.path().join("out");
    std::fs::create_dir_all(&out).expect("mkdir");
    let (mut rx, addr) = receiver(dir.path(), |_| {});
    let mut cmd = qconvoy(dir.path());
    cmd.args(["send", "--peer", &addr, "--key-file"])
        .arg(dir.path().join("k.key"))
        .arg("--watch")
        .arg(&out);
    let mut tx = Running::spawn(cmd);
    std::fs::write(out.join(".hidden"), b"skipped").expect("write");
    std::fs::write(out.join("w.txt"), b"watched").expect("write");
    tx.wait_line("landed ", Duration::from_secs(30));
    rx.wait_line("received w.txt", Duration::from_secs(10));
    // The source is removed after the landed line is printed.
    let end = std::time::Instant::now() + Duration::from_secs(10);
    while out.join("w.txt").exists() && std::time::Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!out.join("w.txt").exists());
    assert!(out.join(".hidden").exists());
    #[cfg(unix)]
    {
        qconvoy_sys::stop::request_stop(tx.child.id(), qconvoy_sys::stop::StopEvent::Terminate)
            .expect("signal");
        assert_eq!(tx.wait_exit(Duration::from_secs(20)).code(), Some(0));
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_running_receiver_has_core_dumps_off() {
    use std::os::unix::fs::MetadataExt;
    let _watchdog = watchdog("a_running_receiver_has_core_dumps_off");
    let dir = TempDir::new("dumps");
    let (rx, _) = receiver(dir.path(), |_| {});
    let proc = std::path::PathBuf::from(format!("/proc/{}", rx.child.id()));
    let limits = std::fs::read_to_string(proc.join("limits")).expect("read limits");
    let core: Vec<&str> = limits
        .lines()
        .find(|l| l.starts_with("Max core file size"))
        .expect("core line")
        .split_whitespace()
        .collect();
    assert_eq!(core[4..6], ["0", "0"], "{limits}");
    // A process that is not dumpable has its /proc entries owned by root.
    let me = std::fs::metadata(dir.path()).expect("stat").uid();
    if me != 0 {
        let owner = std::fs::metadata(proc.join("status")).expect("stat").uid();
        assert_eq!(owner, 0, "prctl PR_SET_DUMPABLE 0 not in effect");
    }
}
