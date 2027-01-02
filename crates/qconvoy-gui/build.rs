//! Embeds in the Windows binaries the application manifest, Common Controls
//! 6, which draws the controls with the system theme, each program's icon,
//! which Explorer shows for the file (`qconvoy.ico` in `qconvoy-send.exe`,
//! `qconvoy-receive.ico` in `qconvoy-receive.exe`), and each program's
//! version information. Other targets need nothing.

#[path = "../qconvoy-cli/win_res.rs"]
mod win_res;

use std::path::PathBuf;

/// Each program, the icon it carries from `packaging/icons`, and its
/// `FileDescription`.
const PROGRAMS: [(&str, &str, &str); 2] = [
    ("qconvoy-send", "qconvoy", "QConvoy Send"),
    ("qconvoy-receive", "qconvoy-receive", "QConvoy Receive"),
];

fn main() -> Result<(), String> {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=../qconvoy-cli/win_res.rs");
    for (_, icon, _) in PROGRAMS {
        println!("cargo::rerun-if-changed=../../packaging/icons/{icon}.ico");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }
    // link.exe and rust-lld (lld-link) both write the manifest resource and
    // take a .res as an input.
    println!("cargo::rustc-link-arg-bins=/MANIFEST:EMBED");
    println!(
        "cargo::rustc-link-arg-bins=/MANIFESTDEPENDENCY:type='win32' \
         name='Microsoft.Windows.Common-Controls' version='6.0.0.0' \
         processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
    );
    let out = PathBuf::from(std::env::var("OUT_DIR").map_err(|e| format!("OUT_DIR: {e}"))?);
    let build_version = win_res::build_version();
    for (bin, icon, description) in PROGRAMS {
        let res = out.join(format!("{bin}.res"));
        let file = format!("{bin}.exe");
        let version = win_res::Version {
            version: &build_version,
            description,
            file: &file,
        };
        let ico = format!("../../packaging/icons/{icon}.ico");
        win_res::write(ico.as_ref(), &version, &res)?;
        println!("cargo::rustc-link-arg-bin={bin}={}", res.display());
    }
    Ok(())
}
