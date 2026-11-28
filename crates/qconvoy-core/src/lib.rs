//! QConvoy transport: the receiver, the sender, staging, landing, records,
//! configuration, key files and the worker threads that run them.
//!
//! `qconvoy-proto` supplies the wire format and the session state machines;
//! this crate supplies the sockets, files, clocks and threads.

#![forbid(unsafe_code)]

pub mod cancel;
pub mod clock;
pub mod config;
pub mod durable;
pub mod escape;
mod hex;
pub mod keyfile;
pub mod landing;
mod platform;
pub mod receiver;
pub mod records;
pub mod sender;
pub mod settings;
pub mod staging;
#[cfg(test)]
mod testutil;
pub mod wire;
pub mod workers;
