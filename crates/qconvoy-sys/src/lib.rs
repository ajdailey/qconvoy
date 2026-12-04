//! Operating-system calls that `std` does not expose: stop requests from
//! signals and console events, the hidden key prompt, source files opened
//! without following a link, core dumps off, an environment write while
//! the process runs one thread, and Windows file ACLs and identity.
//!
//! Every `unsafe` block outside the GUI crates is in this crate, each with a
//! `// SAFETY:` comment.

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

pub mod dump;
pub mod env;
pub mod file;
pub mod prompt;
pub mod service;
pub mod stop;
#[cfg(windows)]
pub mod windows_acl;
