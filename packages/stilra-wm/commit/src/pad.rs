//! A window waiting for its client to answer a resize shows its last buffer at
//! the old size. Where that buffer does not reach the new tile, its edge pixels
//! repeat outward, so a retiled window never shows a blank area. Terminals and
//! most apps have a uniform edge, so the padding reads as the window itself.
use wm_state::State;
use wm_state::Surface;

/// Whether `surface` pads its buffer inside its content area right now.
#[inline]
pub fn active(surface: &Surface) -> bool {
    surface.size.waiting()
        && surface.image.w > 0
        && surface.image.h > 0
        && !surface.image.ten_bit
        && surface.image.hdr.is_none()
        && surface.buffer_rect().clip(surface.content()) != surface.content()
}

/// Pad behaviour of the compositor.
pub trait PadState {
    /// While a window pads its buffer, any commit may change the repeated edge
    /// pixels, and the commit that answers its size removes the padding.
    fn damage_padding(&mut self, index: usize);
}

impl PadState for State {
    #[inline]
    fn damage_padding(&mut self, index: usize) {
        let surface = &mut self.surfaces[index];
        let padded = active(surface);
        let answered = surface.size.committed();

        if surface.rect.is_none() || !(padded || answered) {
            return;
        }

        let content = surface.content();
        self.dirty.add(content);
    }
}
