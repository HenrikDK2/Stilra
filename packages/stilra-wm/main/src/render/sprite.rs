//! The software cursor on KMS outputs without a cursor plane: the XR30 blends are in
//! `wm_core::sprite`, the check of what lies under the sprite is here.

use wm_core::layout::Rect;

pub(crate) use wm_core::sprite::{blend_xr30_row, expand_xr30};

/// Whether the composed SDR frame holds what lies under `sprite` on an HDR output: no
/// surface paints there in output space, so `blend_sdr_row` applies.
pub(crate) fn sdr_under(state: &crate::state::State, sprite: Rect) -> bool {
    use crate::render::hdr_surface::Image;

    !state.surfaces.iter().any(|surface| {
        let shown = surface.buffer_rect().clip(sprite);

        surface.rect.is_some()
            && shown.w > 0
            && shown.h > 0
            && surface
                .image
                .hdr
                .as_deref()
                .and_then(Image::output_path)
                .is_some()
    })
}
