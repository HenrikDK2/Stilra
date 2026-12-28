//! What the renderer keeps for one monitor while several share it.
use super::{Renderer, cursor};
use std::io::Result;
use stilra_sys_vulkan::vk;
use wm_core::layout::Rect;

#[cfg(feature = "unit-tests")]
mod tests;

/// The images and readback of a monitor that is not being drawn.
pub(crate) struct View {
    screen: vk::Screen,
    direct: bool,
    hdr_scene: bool,
    capture: wm_gpu::capture::Readback,
    mirror: wm_gpu::dumb::Mirroring,
    cursor: cursor::Sprite,
}

impl View {
    /// The monitor is elsewhere on the desktop; its images keep their size.
    pub(crate) fn move_to(&mut self, area: Rect) {
        self.screen.move_to(area.x, area.y);
    }

    /// Whether this monitor's stored GPU readback completed cleanly for `epoch`.
    pub(crate) fn capture_fresh(&self, epoch: u64) -> bool {
        !self.direct && !self.capture.pending() && self.capture.completed_epoch() == Some(epoch)
    }
}

impl Renderer {
    /// Whether the active monitor's GPU readback completed cleanly for `epoch`.
    pub(crate) fn capture_fresh(&self, epoch: u64) -> bool {
        !self.core.direct
            && !self.core.capture.pending()
            && self.core.capture.completed_epoch() == Some(epoch)
    }

    /// Images for the monitor that shows `area`; nothing is drawn in them yet.
    pub(crate) fn new_view(&self, area: Rect) -> Result<View> {
        Ok(View {
            screen: self.core.canvas.new_screen(super::scene::area(area))?,
            direct: true,
            hdr_scene: false,
            capture: Default::default(),
            mirror: Default::default(),
            cursor: Default::default(),
        })
    }

    /// Exchanges the monitor this renderer draws with the one of `view`.
    pub(crate) fn swap_view(&mut self, view: &mut View) {
        use std::mem::swap;

        self.core.canvas.swap_screen(&mut view.screen);
        swap(&mut self.core.direct, &mut view.direct);
        swap(&mut self.hdr_scene, &mut view.hdr_scene);
        swap(&mut self.core.capture, &mut view.capture);
        swap(&mut self.core.mirror, &mut view.mirror);
        swap(&mut self.cursor, &mut view.cursor);
    }

    /// Frees the images of a monitor that is gone.
    pub(crate) fn drop_view(&self, view: View) -> Result<()> {
        self.core.canvas.drop_screen(view.screen)
    }
}
