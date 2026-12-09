//! QConvoy wire format, Noise session and message state machines.
//!
//! This crate performs no I/O: callers pass it bytes and records and carry out
//! the actions it returns. `PROTOCOL.md` at the repository root is the
//! normative definition.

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

pub mod admission;
pub mod deadline;
pub mod frame;
pub mod framing;
#[cfg(any(test, fuzzing))]
pub mod fuzzing;
pub mod id;
pub mod key;
pub mod limits;
#[cfg(test)]
mod loopback;
pub mod names;
pub mod noise;
pub mod offer;
pub mod preamble;
pub mod reason;
pub mod receiver;
mod resolver;
pub mod sender;
#[cfg(test)]
mod vectors;
