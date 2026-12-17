//! Which HDR frames skip the light image (`Paint::light_encoded`): every damaged
//! pixel then has one opaque source, so blending in light is not needed.
use crate::effects::Scene;
use crate::render::hdr_surface::Image;
use crate::state::State;
use stilra_sys_vulkan::vk::Shown;
use wm_core::layout::Rect;

/// Whether an opaque "direct" or "copy" image paints every pixel of `damage`
/// in the light pass, as `submit` clips it.
pub(super) fn covered(scene: &Scene<'_>, state: &State, damage: Rect) -> bool {
    scene.ordered().any(|surface| {
        let path = surface.hdr.as_deref().and_then(Image::output_path);

        path.is_some_and(|path| path != "over")
            && surface.rect.is_some()
            && !state.overlay_shows(surface.id)
            && surface.buffer_rect().clip(surface.content()).clip(damage) == damage
    })
}

/// Whether the light pass over `pq` draws opaque sources only and nothing reads
/// the light image afterwards: no ICC cube and no sprite over HDR codes.
pub(super) fn encodes_directly(
    scene: &Scene<'_>,
    state: &State,
    pq: &[Rect],
    shown: &[Shown],
    icc: bool,
) -> bool {
    let over_codes = shown.iter().any(|item| {
        matches!(
            item,
            Shown::Sprite {
                over_codes: true,
                ..
            }
        )
    });

    let direct = !icc && !over_codes && !pq.iter().any(|&damage| blends(scene, state, damage));
    if direct {
        stilra_sys::opt_active!("hdr-direct-encode");
    }
    direct
}

/// Whether an "over" image, which blends by coverage, shows inside `damage`.
fn blends(scene: &Scene<'_>, state: &State, damage: Rect) -> bool {
    scene.ordered().any(|surface| {
        let path = surface.hdr.as_deref().and_then(Image::output_path);

        path == Some("over")
            && surface.rect.is_some()
            && !state.overlay_shows(surface.id)
            && super::scene::visible(surface.buffer_rect().clip(surface.content()).clip(damage))
    })
}
