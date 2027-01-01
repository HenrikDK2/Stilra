//! What a client says about its content: kind, tearing and transparency. Each hint follows the
//! commit boundaries of the surface's buffer.
use crate::state::{State, Surface};

pub use wm_commit_model::hints::OPAQUE;
pub use wm_trace_model::ContentKind;

/// `State` operations of this module.
pub(crate) trait HintsStateOps {
    /// Kind of content the surface with this window id declared.
    fn content_kind(&self, id: u32) -> ContentKind;

    /// Whether adaptive sync suits the surface: still images and fixed-rate
    /// video gain nothing from it.
    fn allows_adaptive_sync(&self, id: u32) -> bool;
}

impl HintsStateOps for State {
    fn content_kind(&self, id: u32) -> ContentKind {
        self.surfaces
            .iter()
            .find(|surface| surface.id == id)
            .map_or(ContentKind::None, |surface| {
                surface.hints.content_type.current()
            })
    }

    fn allows_adaptive_sync(&self, id: u32) -> bool {
        !matches!(
            self.content_kind(id),
            ContentKind::Photo | ContentKind::Video
        )
    }
}

/// `Surface` operations of this module.
pub(crate) trait HintsSurfaceOps {
    fn full_opacity(&self) -> bool;
}

impl HintsSurfaceOps for Surface {
    #[inline]
    fn full_opacity(&self) -> bool {
        self.material.effects.opacity == 100 && self.hints.alpha_modifier.current() == OPAQUE
    }
}
