//! What this frame shows without composing it, asked by colour and composition code.

use crate::state::{State, Surface};
use stilra_color::ColorDescription;

impl State {
    /// A KMS overlay plane shows surface `id` this frame, so composition skips it.
    pub(crate) fn overlay_shows(&self, id: u32) -> bool {
        self.plane_overlays()
            .any(|overlay| overlay.is_some_and(|layer| layer.id == id))
    }

    /// The layers of this frame's overlay planes; empty unless KMS shows them.
    fn plane_overlays(&self) -> impl Iterator<Item = Option<&crate::render::planes::Layer>> {
        let planner = self
            .direct
            .planes
            .as_ref()
            .filter(|_| self.direct.scanout.is_some() && !self.capture.blocks_direct());
        let plan = planner.and_then(|planner| planner.current());

        plan.into_iter()
            .flat_map(|plan| plan.overlays)
            .flatten()
            .map(move |overlay| planner.and_then(|planner| planner.layer(overlay.surface)))
    }

    /// The opaque fullscreen copy path: source and output descriptions match.
    pub(crate) fn hdr_output_copy(
        &self,
        surface: &Surface,
        source: &ColorDescription,
        opaque: bool,
    ) -> bool {
        opaque
            && surface.image.ten_bit
            && self.model.fullscreen(surface.id)
            && self
                .render
                .output_color
                .as_ref()
                .is_some_and(|output| output.description == *source)
    }
}
