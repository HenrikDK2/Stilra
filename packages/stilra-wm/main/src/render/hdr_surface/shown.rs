//! What this frame shows without composing it, asked by colour and composition code.

use crate::state::{State, Surface};
use stilra_color::ColorDescription;

/// Hdr shown behaviour of the compositor.
pub(crate) trait HdrShownState {
    /// A KMS overlay plane shows surface `id` this frame, so composition skips it.
    fn overlay_shows(&self, id: u32) -> bool;
}

impl HdrShownState for State {
    #[inline]
    fn overlay_shows(&self, id: u32) -> bool {
        plane_overlays(self).any(|overlay| overlay.is_some_and(|layer| layer.id == id))
    }
}

/// The layers of this frame's overlay planes; empty unless KMS shows them.
fn plane_overlays(state: &State) -> impl Iterator<Item = Option<&crate::render::planes::Layer>> {
    let planner = state
        .direct
        .planes
        .as_ref()
        .filter(|_| state.direct.scanout.is_some() && !state.capture.blocks_direct());
    let plan = planner.and_then(|planner| planner.current());

    plan.into_iter()
        .flat_map(|plan| plan.overlays)
        .flatten()
        .map(move |overlay| planner.and_then(|planner| planner.layer(overlay.surface)))
}

/// The opaque fullscreen copy path: source and output descriptions match.
pub(crate) fn hdr_output_copy(
    state: &State,
    surface: &Surface,
    source: &ColorDescription,
    opaque: bool,
) -> bool {
    opaque
        && surface.image.ten_bit
        && state.model.fullscreen(surface.id)
        && state
            .render
            .output_color
            .as_ref()
            .is_some_and(|output| output.description == *source)
}
