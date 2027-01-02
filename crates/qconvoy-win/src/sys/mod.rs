//! The platform module: every Win32 call of the crate, and its only
//! `unsafe`, each block with a `// SAFETY:` comment. The rest of the crate
//! calls the safe functions here.

pub mod announcer;
pub mod buttons;
mod checks;
pub mod controls;
pub mod cue;
pub mod dark;
pub mod droptarget;
pub mod edits;
mod event;
pub mod gdi;
pub mod links;
pub mod listener;
pub mod menu;
pub mod menubar;
pub mod message;
mod msgloop;
mod notify;
pub mod process;
pub mod query;
pub mod rows;
pub mod shell;
pub mod svg;
pub mod theme;
mod tips;
pub mod window;
mod wndproc;

pub use window::{Event, Handler, Hwnd, Notify, Rect};
