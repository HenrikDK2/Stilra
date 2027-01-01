//! What the renderer keeps for one monitor while several share it.
use super::Renderer;
use std::io::Result;
use wm_core::layout::Rect;
pub(crate) use wm_scanout_model::views::Images as View;

#[cfg(feature = "unit-tests")]
mod tests;

/// Gpu view behaviour of the renderer.
pub(crate) trait GpuViewRenderer {
    /// Whether the active monitor's GPU readback completed cleanly for `epoch`.
    fn capture_fresh(&self, epoch: u64) -> bool;
    /// Images for the monitor that shows `area`; nothing is drawn in them yet.
    fn new_view(&self, area: Rect) -> Result<View>;
    /// Exchanges the monitor this renderer draws with the one of `view`.
    fn swap_view(&mut self, view: &mut View);
    /// Frees the images of a monitor that is gone.
    fn drop_view(&self, view: View) -> Result<()>;
}

impl GpuViewRenderer for Renderer {
    fn capture_fresh(&self, epoch: u64) -> bool {
        !self.core.direct
            && !self.core.capture.pending()
            && self.core.capture.completed_epoch() == Some(epoch)
    }

    fn new_view(&self, area: Rect) -> Result<View> {
        Ok(View {
            screen: self.core.canvas.new_screen(super::scene::area(area))?,
            direct: true,
            hdr_scene: false,
            capture: Default::default(),
            mirror: Default::default(),
            cursor: Default::default(),
        })
    }

    fn swap_view(&mut self, view: &mut View) {
        use std::mem::swap;

        self.core.canvas.swap_screen(&mut view.screen);
        swap(&mut self.core.direct, &mut view.direct);
        swap(&mut self.hdr_scene, &mut view.hdr_scene);
        swap(&mut self.core.capture, &mut view.capture);
        swap(&mut self.core.mirror, &mut view.mirror);
        swap(&mut self.cursor, &mut view.cursor);
    }

    #[inline]
    fn drop_view(&self, view: View) -> Result<()> {
        self.core.canvas.drop_screen(view.screen)
    }
}
