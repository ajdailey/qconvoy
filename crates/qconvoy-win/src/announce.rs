//! Screen reader announcements held for a later loop turn, so they follow
//! the focus move the render that requested them makes: Narrator drops
//! speech that a later focus change interrupts. Until the window has been
//! open for [`OPEN_DELAY`] the queue only holds them, since the speech of
//! a window that has just opened drops them too.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::time::Duration;

use crate::sys::Hwnd;
use crate::sys::announcer::{Announcer, Speak};

/// How long after the first paint the window's announcements start:
/// longer than Narrator takes to start speaking a window that has just
/// opened (assumed, not measured).
pub const OPEN_DELAY: Duration = Duration::from_millis(500);

/// The most announcements held before [`OPEN_DELAY`] has passed; the
/// oldest give way.
const HELD: usize = 32;

/// What an announcement reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A connection indicator change: each is spoken.
    Connection,
    /// A status line message: the latest replaces the waiting ones.
    Status,
}

/// The announcements waiting for a loop turn, raised on the status line's
/// element.
pub struct Queue {
    announcer: Announcer,
    open: Cell<bool>,
    waiting: RefCell<VecDeque<(Kind, String)>>,
}

impl Queue {
    /// A closed queue raising on `status`.
    pub fn new(status: Hwnd) -> Queue {
        Queue {
            announcer: Announcer::attach(status),
            open: Cell::new(false),
            waiting: RefCell::new(VecDeque::new()),
        }
    }

    /// Adds `text`; true when the queue is open and was empty, so the
    /// caller schedules [`Queue::raise`].
    pub fn push(&self, kind: Kind, text: String) -> bool {
        let mut q = self.waiting.borrow_mut();
        let first = q.is_empty();
        if !self.open.get() && q.len() >= HELD {
            q.pop_front();
        }
        q.push_back((kind, text));
        first && self.open.get()
    }

    /// Opens the queue; true when announcements wait.
    pub fn open(&self) -> bool {
        self.open.set(true);
        !self.waiting.borrow().is_empty()
    }

    /// Raises the waiting announcements in order, of the status messages
    /// only the last, which would replace the others, and empties the queue.
    pub fn raise(&self) {
        let waiting = self.waiting.take();
        let last = waiting.iter().rposition(|(k, _)| *k == Kind::Status);
        for (i, (kind, text)) in waiting.into_iter().enumerate() {
            if kind == Kind::Status && Some(i) != last {
                continue;
            }
            let (activity, speak) = match kind {
                Kind::Connection => ("qconvoy-connection", Speak::Each),
                Kind::Status => ("qconvoy-status", Speak::Latest),
            };
            self.announcer.notify(&text, activity, speak);
        }
    }
}
