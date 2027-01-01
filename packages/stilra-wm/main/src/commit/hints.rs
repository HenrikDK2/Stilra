//! What a client says about its content: kind, tearing and transparency. Each hint follows the
//! commit boundaries of the surface's buffer.
use crate::state::{State, Surface};

pub use wm_commit_model::hints::{OPAQUE, Tearing};
pub use wm_trace_model::ContentKind;

impl State {
    /// Kind of content the surface with this window id declared.
    pub(crate) fn content_kind(&self, id: u32) -> ContentKind {
        self.surfaces
            .iter()
            .find(|surface| surface.id == id)
            .map_or(ContentKind::None, |surface| {
                surface.hints.content_type.current()
            })
    }

    /// Whether adaptive sync suits the surface: still images and fixed-rate
    /// video gain nothing from it.
    pub(crate) fn allows_adaptive_sync(&self, id: u32) -> bool {
        !matches!(
            self.content_kind(id),
            ContentKind::Photo | ContentKind::Video
        )
    }
}

impl Surface {
    pub(crate) fn full_opacity(&self) -> bool {
        self.material.effects.opacity == 100 && self.hints.alpha_modifier.current() == OPAQUE
    }
}
