//! Compiles the program icons into a GResource for a Linux target; other
//! targets build an empty crate and need nothing.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo::rerun-if-changed=icons.gresource.xml");
    println!("cargo::rerun-if-changed=../../assets/icons/app");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return;
    }
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap_or_default());
    let status = Command::new("glib-compile-resources")
        .arg("--sourcedir=../../assets/icons/app")
        .arg(format!(
            "--target={}",
            out.join("qconvoy-gtk.gresource").display()
        ))
        .arg("icons.gresource.xml")
        .status();
    match status {
        Ok(s) if s.success() => {}
        Ok(s) => panic!("glib-compile-resources failed: {s}"),
        Err(e) => panic!("glib-compile-resources not found (install libglib2.0-dev-bin): {e}"),
    }
}
