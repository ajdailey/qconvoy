//! Operating-system calls that `std` does not expose: stop requests from
//! signals and console events, the hidden key prompt, and Windows file ACLs.
//!
//! Every `unsafe` block outside the GUI crates is in this crate, each with a
//! `// SAFETY:` comment.

pub mod prompt;
pub mod stop;
#[cfg(windows)]
pub mod windows_acl;
