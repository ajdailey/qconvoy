//! Win32 frontends of the QConvoy GUI programs, Windows only: on other
//! targets the crate is empty.
//!
//! The views implement `qconvoy-app`'s view traits and forward every input
//! to its controllers; they hold no domain state and make no file, network
//! or key call (`.semgrep/gui-no-io.yaml`). Every Win32 call and every
//! `unsafe` block is in [`sys`].

#![cfg(windows)]

pub mod about;
pub mod announce;
pub mod dialogs;
pub mod dispatch;
pub mod fieldmenu;
pub mod focus;
pub mod form;
pub mod frame;
pub mod help;
pub mod icons;
pub mod indicator;
pub mod keydrop;
pub mod layout;
pub mod manage;
pub mod menus;
pub mod palette;
pub mod receive;
pub mod send;
pub mod shell;
#[allow(unsafe_code, reason = "the platform module")]
pub mod sys;
pub mod textfill;
pub mod theme;
