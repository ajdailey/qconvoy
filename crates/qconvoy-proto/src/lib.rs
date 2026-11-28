//! QConvoy wire format, Noise session and message state machines.
//!
//! This crate performs no I/O: callers pass it bytes and records and carry out
//! the actions it returns. `PROTOCOL.md` at the repository root is the
//! normative definition.

#![forbid(unsafe_code)]

pub mod deadline;
pub mod frame;
pub mod framing;
pub mod id;
pub mod key;
pub mod limits;
pub mod listener;
#[cfg(test)]
mod loopback;
pub mod names;
pub mod noise;
pub mod offer;
pub mod preamble;
pub mod reason;
pub mod sender;
#[cfg(test)]
mod vectors;
