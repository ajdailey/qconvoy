//! Command-line surface tests.

use std::process::Command;

fn qconvoy(arg: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_qconvoy"))
        .arg(arg)
        .output()
        .expect("run qconvoy")
}

#[test]
fn version_prints_the_package_version() {
    let out = qconvoy("--version");
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).expect("utf-8");
    assert_eq!(
        text.trim(),
        format!("qconvoy {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn an_unknown_argument_exits_with_status_2() {
    let out = qconvoy("--no-such-option");
    assert_eq!(out.status.code(), Some(2));
}
