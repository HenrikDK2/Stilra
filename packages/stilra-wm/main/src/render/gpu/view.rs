//! What the renderer keeps for one monitor while several share it.
use super::{Renderer, color, cursor};
use std::io::Result;
use stilra_sys_vulkan::vk;
use wm_core::layout::Rect;

#[cfg(feature = "unit-tests")]
mod tests;

/// The images, readback and lookup tables of a monitor that is not being drawn.
pub(crate) struct View {
    screen: vk::Screen,
    direct: bool,
    capture: wm_gpu::capture::Readback,
    mirror: wm_gpu::dumb::Mirroring,
    cursor: cursor::Sprite,
    color: color::Textures,
}

impl View {
    /// The monitor is elsewhere on the desktop; its images keep their size.
    pub(crate) fn move_to(&mut self, area: Rect) {
        self.screen.move_to(area.x, area.y);
    }
}

impl Renderer {
    /// Images for the monitor that shows `area`; nothing is drawn in them yet.
    pub(crate) fn new_view(&self, area: Rect) -> Result<View> {
        Ok(View {
            screen: self.core.canvas.new_screen(super::scene::area(area))?,
            direct: true,
            capture: Default::default(),
            mirror: Default::default(),
            cursor: Default::default(),
            color: Default::default(),
        })
    }

    /// Exchanges the monitor this renderer draws with the one of `view`.
    pub(crate) fn swap_view(&mut self, view: &mut View) {
        use std::mem::swap;

        self.core.canvas.swap_screen(&mut view.screen);
        swap(&mut self.core.direct, &mut view.direct);
        swap(&mut self.core.capture, &mut view.capture);
        swap(&mut self.core.mirror, &mut view.mirror);
        swap(&mut self.cursor, &mut view.cursor);
        swap(&mut self.color, &mut view.color);
    }

    /// Frees the images of a monitor that is gone.
    pub(crate) fn drop_view(&self, view: View) -> Result<()> {
        self.core.canvas.drop_screen(view.screen)
    }
}
