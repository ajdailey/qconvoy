//! Screen reader announcements held for a later loop turn, so they follow
//! the focus move the render that requested them makes: Narrator drops
//! speech that a later focus change interrupts.

use std::cell::RefCell;

use crate::sys::{Hwnd, live};

/// One announcement.
#[derive(PartialEq)]
pub enum Announcement {
    /// The accessible name of a live region ([`live::set_live`]) at the
    /// turn it is raised.
    Live(Hwnd),
    /// A text, as a notification raised on the control.
    Text(Hwnd, String),
}

/// The announcements waiting for the next loop turn.
#[derive(Default)]
pub struct Queue(RefCell<Vec<Announcement>>);

impl Queue {
    /// Adds `a` unless the same one waits; true when the queue was empty,
    /// so the caller schedules [`Queue::raise`].
    pub fn push(&self, a: Announcement) -> bool {
        let mut q = self.0.borrow_mut();
        let first = q.is_empty();
        if !q.contains(&a) {
            q.push(a);
        }
        first
    }

    /// Raises every waiting announcement, in order, and empties the queue.
    pub fn raise(&self) {
        for a in self.0.take() {
            match a {
                Announcement::Live(c) => live::announce(c),
                Announcement::Text(c, text) => live::notify(c, &text),
            }
        }
    }
}
