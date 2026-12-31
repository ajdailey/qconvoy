//! Toolkit-free models, controllers and view traits for `qconvoy-send` and
//! `qconvoy-receive`.
//!
//! A controller lives on the UI thread and is not `Send`. Work that can take
//! longer than a few milliseconds runs on a worker started through
//! [`tasks::Tasks`]; its result comes back as a message the frontend's
//! [`dispatch::Dispatcher`] hands to the controller on the UI thread. Views
//! render what the controller tells them and forward input.

#![forbid(unsafe_code)]
// Restriction lints for code that handles operator and file input; tests are
// exempt.
#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::cast_possible_truncation,
        clippy::dbg_macro,
        clippy::indexing_slicing,
        clippy::mem_forget,
        clippy::print_stdout,
        clippy::string_slice
    )
)]

pub mod about;
pub mod catalog;
pub mod connection;
pub mod dispatch;
pub mod enablement;
pub mod fields;
pub mod flush;
pub mod ink;
pub mod keymap;
pub mod labels;
pub mod last;
pub mod launch;
pub mod logs;
pub mod palette;
pub mod parts;
pub mod prefs;
pub mod profiles;
pub mod receive;
pub mod send;
pub mod tasks;
pub mod update;
pub mod view;
pub mod watchdog;

mod base;

pub use base::{BaseEvent, CloseReport, KeyInfo, ProfileAsk, Startup, ZOOM, load};
#[cfg(test)]
mod lifecycle_tests;
#[cfg(test)]
mod testkit;
