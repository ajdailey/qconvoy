//! Embeds the QConvoy icon in the Windows `qconvoy.exe`, which Explorer
//! shows for the file. Other targets need nothing.

#[path = "icon_res.rs"]
mod icon_res;

use std::path::PathBuf;

fn main() -> Result<(), String> {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=icon_res.rs");
    println!("cargo::rerun-if-changed=../../packaging/icons/qconvoy.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").map_err(|e| format!("OUT_DIR: {e}"))?);
    let res = out.join("qconvoy.res");
    icon_res::write("../../packaging/icons/qconvoy.ico".as_ref(), &res)?;
    // link.exe and rust-lld (lld-link) both take a .res as an input.
    println!("cargo::rustc-link-arg-bin=qconvoy={}", res.display());
    Ok(())
}
