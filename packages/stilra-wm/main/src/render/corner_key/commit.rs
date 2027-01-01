//! The surface commit's corner radii update.
use super::detect_corners;
use crate::render::popup_place::PopupPlaceState as _;
use crate::state::State;
use wm_buffer::shm::Buffer;

/// Behaviour of [`State`] for this module.
pub(crate) trait CornerOutlineState: Sized {
    /// Detects the committed image's rounded corners; `buffer` is the commit's shm buffer.
    fn update_outline_corners(&mut self, index: usize, buffer: Option<&Buffer>);
}

impl CornerOutlineState for State {
    /// Detects the committed image's rounded corners; `buffer` is the commit's shm buffer.
    fn update_outline_corners(&mut self, index: usize, buffer: Option<&Buffer>) {
        let corners = detect_corners(self, index, buffer);
        let surface = &mut self.surfaces[index];
        let changed = corners != surface.decoration.corners;

        if changed {
            surface.decoration.corners = corners;

            if let Some(rect) = surface.rect {
                self.dirty.add(rect);
            }
        }

        if surface.popups.xdg.is_some() && surface.mapped {
            let content = surface.content();
            let geometry = surface.geometry_rect();

            if changed || (corners.rounded() && (content.w, content.h) != (geometry.w, geometry.h))
            {
                self.position_popups();
            }
        }
    }
}
