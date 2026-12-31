//! QConvoy transport: the receiver, the sender, staging, landing, records,
//! configuration, key files and the worker threads that run them.
//!
//! `qconvoy-proto` supplies the wire format and the session state machines;
//! this crate supplies the sockets, files, clocks and threads.

#![forbid(unsafe_code)]
// Restriction lints for code that handles peer and file input; tests are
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

// The test helpers of `tests/common` name this crate.
#[cfg(test)]
extern crate self as qconvoy_core;

pub mod allow;
pub mod cancel;
pub mod clock;
pub mod config;
pub mod durable;
pub mod escape;
#[cfg(any(test, fuzzing))]
pub mod fuzzing;
mod hex;
pub mod keyfile;
pub mod landing;
pub mod logfile;
mod oplog;
mod placement;
mod platform;
pub mod receiver;
pub mod records;
pub mod sender;
pub mod settings;
pub mod source;
pub mod staging;
#[cfg(test)]
mod testutil;
pub mod wire;
pub mod workers;
