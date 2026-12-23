//! Embeds in the Windows `qconvoy.exe` the QConvoy icon, which Explorer
//! shows for the file, and the version information. Other targets need
//! nothing.

#[path = "win_res.rs"]
mod win_res;

use std::path::PathBuf;

fn main() -> Result<(), String> {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=win_res.rs");
    println!("cargo::rerun-if-changed=../../packaging/icons/qconvoy.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").map_err(|e| format!("OUT_DIR: {e}"))?);
    let res = out.join("qconvoy.res");
    let version = win_res::Version {
        version: env!("CARGO_PKG_VERSION"),
        description: "QConvoy",
        file: "qconvoy.exe",
    };
    win_res::write("../../packaging/icons/qconvoy.ico".as_ref(), &version, &res)?;
    // link.exe and rust-lld (lld-link) both take a .res as an input.
    println!("cargo::rustc-link-arg-bin=qconvoy={}", res.display());
    Ok(())
}
