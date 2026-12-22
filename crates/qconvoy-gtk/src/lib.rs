//! GTK 4 frontends of the QConvoy GUI programs, Linux only: on other targets
//! the crate is empty.
//!
//! The views implement `qconvoy-app`'s view traits and forward every input
//! to its controllers; they hold no domain state and make no file, network
//! or key call (`.semgrep/gui-no-io.yaml`). Only GTK 4.12 API is called
//! (`gtk4` feature `v4_12`).

#![cfg(target_os = "linux")]
#![forbid(unsafe_code)]

pub mod about;
pub mod dialogs;
pub mod fieldmenu;
pub mod focus;
pub mod frame;
pub mod help;
pub mod icons;
pub mod indicator;
pub mod keydrop;
pub mod keys;
pub mod lifecycle;
pub mod manage;
pub mod menus;
pub mod open;
pub mod palette;
pub mod receive;
pub mod selection;
pub mod send;
pub mod shell;
pub mod table;
pub mod theme;
pub mod wake;
pub mod widgets;
