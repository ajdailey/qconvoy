//! The connection indicator's word, accessible name and tooltip.

use crate::connection::Connection;
use crate::keymap::Program;

/// The state word beside the dot.
pub fn connection_word(program: Program, c: Connection) -> &'static str {
    match (program, c) {
        (Program::Send, Connection::Idle) => "Not connected",
        (Program::Send, Connection::Pending) => "Connecting",
        (Program::Send, Connection::Up) => "Connected",
        (Program::Receive, Connection::Idle) => "Stopped",
        (Program::Receive, Connection::Pending) => "Starting",
        (Program::Receive, Connection::Up) => "Listening",
        (_, Connection::Failed) => "Failed",
    }
}

/// The indicator's accessible name, also the text announced for a change
/// the operator did not start.
pub fn connection_name(program: Program, c: Connection) -> String {
    let what = match program {
        Program::Send => "Connection",
        Program::Receive => "Receiver",
    };
    format!("{what}: {}", connection_word(program, c))
}

/// The indicator's tooltip.
pub fn connection_hint(program: Program, c: Connection) -> &'static str {
    match (program, c) {
        (Program::Send, Connection::Idle) => "No connection to the receiver yet",
        (Program::Send, Connection::Pending) => "Connecting to the receiver",
        (Program::Send, Connection::Up) => "The receiver accepted the key",
        (Program::Send, Connection::Failed) => {
            "The last connection failed; the status message says why"
        }
        (Program::Receive, Connection::Idle) => "The receiver is stopped",
        (Program::Receive, Connection::Pending) => "The receiver is starting",
        (Program::Receive, Connection::Up) => "The receiver is listening for senders",
        (Program::Receive, Connection::Failed) => {
            "The receiver did not start; the status message says why"
        }
    }
}
