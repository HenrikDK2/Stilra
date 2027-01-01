//! `wp_color_representation_v1` state of a surface: alpha mode, YUV coefficients and range.

use wayland_protocols::wp::color_representation::v1::server::wp_color_representation_surface_v1 as repr;
use wm_buffer::representation::{
    AlphaMode, ChromaLocation, Coefficients, Range, SurfaceRepresentation,
};
use wm_buffer::staged::Update;

#[derive(Clone, Copy, Default)]
pub struct PendingRepresentation {
    pub alpha_mode: Option<AlphaMode>,
    pub coefficients_and_range: Option<(Coefficients, Range)>,
    pub chroma_location: Update<ChromaLocation>,
}

impl PendingRepresentation {
    pub fn apply(self, mut base: SurfaceRepresentation) -> SurfaceRepresentation {
        if let Some(alpha) = self.alpha_mode {
            base.alpha_mode = alpha;
        }

        if let Some((coefficients, range)) = self.coefficients_and_range {
            base.coefficients = coefficients;
            base.range = range;
        }

        self.chroma_location.apply(&mut base.chroma_location);

        base
    }
}

#[derive(Default)]
pub struct RepresentationState {
    pub object: Option<repr::WpColorRepresentationSurfaceV1>,
    pub pending: Option<PendingRepresentation>,
    pub cached: Option<SurfaceRepresentation>,
    pub current: SurfaceRepresentation,
}

impl RepresentationState {
    /// The representation applied by the last commit.
    #[inline]
    pub fn current(&self) -> SurfaceRepresentation {
        self.current
    }

    #[inline]
    pub fn next(&self) -> SurfaceRepresentation {
        self.pending
            .unwrap_or_default()
            .apply(self.cached.unwrap_or(self.current))
    }

    pub fn cache(&mut self) {
        if let Some(next) = self.pending.take() {
            self.cached = Some(next.apply(self.cached.unwrap_or(self.current)));
        }
    }

    pub fn discard_cache(&mut self) {
        self.cached = None;
    }
}
