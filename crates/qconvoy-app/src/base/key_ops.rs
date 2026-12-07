//! The outcome of a key load, from any path: a key file read, a typed or
//! pasted key, a written key file.

use super::{Base, KeyInfo};
use crate::catalog::{self, Text};
use crate::fields::Fields;
use crate::view::WindowView;

impl<M: Send + 'static, F: Fields, P> Base<M, F, P> {
    /// Shows `key` as the key in use. A key error still on the status line
    /// is replaced by Ready.
    pub fn key_loaded(&mut self, view: &mut dyn WindowView, key: KeyInfo) {
        view.set_fingerprint(Some(&key.fingerprint));
        self.key = Some(key);
        if self.key_error.take().is_some_and(|e| e == self.status) {
            self.set_status(view, catalog::text(Text::Ready).to_string());
        }
    }

    /// Logs a failed key load and shows it on the status line until a later
    /// key load or another status replaces it.
    pub fn key_failed(&mut self, view: &mut dyn WindowView, text: String) {
        self.fail(view, text.clone());
        self.key_error = Some(text);
    }
}
