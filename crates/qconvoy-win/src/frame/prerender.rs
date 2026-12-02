//! The UI icons of both inks rendered on a worker after the window shows,
//! so the first switch to the theme not in use only makes handles from
//! cached pixels.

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
