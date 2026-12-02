//! Work handed to a worker after the window shows: the UI icons of both
//! inks, so the first switch to the theme not in use only makes handles from
//! cached pixels, and a throwaway password edit, so the first Enter Key
//! dialog does not pay the system's first-password-edit cost on the UI
//! thread.

use std::sync::{Arc, PoisonError};

use qconvoy_app::tasks::CancelToken;

use super::{Frame, FrameController};
use crate::dispatch::Wake;

impl<C: FrameController> Frame<C> {
    /// Hands the icons the window's cache has not rendered to a worker,
    /// which posts [`Wake::Icons`] when it is done. Called after the first
    /// paint and after a DPI change; a render for a replaced cache is
    /// dropped on arrival.
    pub(super) fn render_icons(&self) {
        let Some(render) = self.current.icons().render() else {
            return;
        };
        let slot = Arc::clone(&self.rendered);
        let window = self.window;
        let work = Box::new(move |token: &CancelToken| {
            if let Some(done) = render.run(token) {
                *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(done);
                Wake::Icons.post(window);
            }
        });
        self.shell
            .with("render-icons", |c| c.start_view_render(work));
    }

    /// Creates and destroys a hidden password edit on a worker. Called once,
    /// after the first paint.
    pub(super) fn warm_password_edit(&self) {
        let work = Box::new(|_: &CancelToken| crate::sys::controls::warm_password_edit());
        self.shell
            .with("warm-password", |c| c.start_view_render(work));
    }

    /// [`Wake::Icons`]: puts the worker's pixels into the cache.
    pub(super) fn icons_rendered(&self) {
        let done = self
            .rendered
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(done) = done {
            self.current.icons().fill(done);
        }
    }
}
