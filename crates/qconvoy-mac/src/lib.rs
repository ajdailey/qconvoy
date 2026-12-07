//! AppKit frontends of the QConvoy GUI programs, macOS only: on other
//! targets the crate holds only its SVG reader, which its tests run.
//!
//! The views implement `qconvoy-app`'s view traits and forward every input
//! to its controllers; they hold no domain state and make no file, network
//! or key call (`.semgrep/gui-no-io.yaml`). Every `unsafe` block is in
//! `sys`, each with a `// SAFETY:` comment.

#[cfg(target_os = "macos")]
pub mod about;
#[cfg(target_os = "macos")]
pub mod dialogs;
#[cfg(target_os = "macos")]
pub mod focus;
#[cfg(target_os = "macos")]
pub mod frame;
#[cfg(target_os = "macos")]
pub mod help;
#[cfg(target_os = "macos")]
pub mod icons;
#[cfg(target_os = "macos")]
pub mod indicator;
#[cfg(target_os = "macos")]
pub mod keydrop;
#[cfg(target_os = "macos")]
pub mod lifecycle;
#[cfg(target_os = "macos")]
pub mod manage;
#[cfg(target_os = "macos")]
pub mod menus;
#[cfg(target_os = "macos")]
pub mod open;
#[cfg(target_os = "macos")]
pub mod palette;
#[cfg(target_os = "macos")]
pub mod receive;
#[cfg(target_os = "macos")]
pub mod send;
#[cfg(target_os = "macos")]
pub mod settings;
#[cfg(target_os = "macos")]
pub mod shell;
pub mod svg;
#[cfg(target_os = "macos")]
pub mod sys;
#[cfg(target_os = "macos")]
pub mod table;
#[cfg(target_os = "macos")]
pub mod theme;
#[cfg(target_os = "macos")]
pub mod wake;
#[cfg(target_os = "macos")]
pub mod widgets;
