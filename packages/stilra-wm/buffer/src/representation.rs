//! How a surface's pixels encode color (`wp_color_representation_v1`): alpha mode,
//! matrix, range and chroma location.
use wayland_protocols::wp::color_representation::v1::server::wp_color_representation_surface_v1 as repr;

pub use repr::{AlphaMode, ChromaLocation, Coefficients, Range};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SurfaceRepresentation {
    pub alpha_mode: AlphaMode,
    pub coefficients: Coefficients,
    pub range: Range,
    pub chroma_location: Option<ChromaLocation>,
}

impl Default for SurfaceRepresentation {
    fn default() -> Self {
        Self {
            alpha_mode: AlphaMode::PremultipliedElectrical,
            coefficients: Coefficients::Identity,
            range: Range::Full,
            chroma_location: None,
        }
    }
}
