//! Whether the composed SDR frame holds what lies under the software cursor.

use wm_core_api::layout::Rect;

/// Whether the composed SDR frame holds what lies under `sprite` on an HDR output: no
/// surface paints there in output space, so `blend_sdr_row` applies.
pub fn sdr_under(state: &wm_state::State, sprite: Rect) -> bool {
    use wm_commit_model::hdr_image::Image;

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
