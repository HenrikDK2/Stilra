//! What a client says about its content: colour description, transparency, kind and tearing.
//! No `State`.

use crate::{hints, representation::RepresentationState};
use stilra_color::ColorDescription;
use wm_buffer::staged::{Staged, Update};
use wm_trace_model::ContentKind;

/// `wp_color_management_v1` state of a surface: the description its buffers are in.
#[derive(Default)]
pub struct SurfaceColor {
    pub managed: bool,
    pub pending: Update<ColorDescription>,
    pub cached: Update<ColorDescription>,
    pub current: Option<ColorDescription>,
}

impl SurfaceColor {
    #[cfg(feature = "unit-tests")]
    pub fn described_for_test(description: ColorDescription) -> Self {
        Self {
            current: Some(description),
            ..Self::default()
        }
    }
}

#[inline]
pub fn cache(color: &mut Option<Box<SurfaceColor>>) {
    if let Some(c) = color {
        c.cached.cache(&mut c.pending);
    }
}

/// What the client says about its content: colours, transparency, kind and tearing.
pub struct ContentHints {
    pub representation: Option<Box<RepresentationState>>,
    pub color: Option<Box<SurfaceColor>>,
    pub alpha_modifier: Staged<u32>,
    pub content_type: Staged<ContentKind>,
    pub tearing: hints::Tearing,
}

impl Default for ContentHints {
    fn default() -> Self {
        Self {
            representation: None,
            color: None,
            alpha_modifier: Staged::new(hints::OPAQUE),
            content_type: Staged::new(Default::default()),
            tearing: Default::default(),
        }
    }
}
