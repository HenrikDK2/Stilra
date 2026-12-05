// Surfaces whose backdrop blur covers only a client-set region.
use super::{Rect, Surface, paint::paint};
use crate::{
    effects::{Cache, Scene},
    trace::Trace,
};

pub(super) struct Limited<'a> {
    pub backdrop: &'a mut Cache,
    pub scene: Scene<'a>,
    pub frame: &'a mut [u8],
    pub stride: usize,
    pub trace: &'a mut Trace,
}

impl Limited<'_> {
    /// Plain composite everywhere, then the blurred composite over the region.
    /// A piece that covers the damage needs no plain pass.
    pub fn paint(
        &mut self,
        surface: &Surface,
        tile: Rect,
        area: Rect,
        background: Option<[u8; 4]>,
    ) {
        if !surface.blur_covers(area) {
            paint::<true>(
                self.frame,
                self.stride,
                surface,
                tile,
                area,
                background,
                false,
            );
        }

        for piece in surface.blur_pieces(area) {
            self.backdrop.paint(
                self.scene,
                surface,
                piece,
                self.frame,
                self.stride,
                self.trace,
            );
            paint::<true>(self.frame, self.stride, surface, tile, piece, None, true);
        }
    }
}
