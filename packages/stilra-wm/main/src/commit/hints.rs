//! What a client says about its content: kind, tearing and transparency. Each hint follows the
//! commit boundaries of the surface's buffer.
use crate::state::{State, Surface};
use wayland_protocols::wp::content_type::v1::server::wp_content_type_v1 as content;

/// `wp_alpha_modifier_v1` multiplier meaning "no change": the full 32-bit range.
pub const OPAQUE: u32 = u32::MAX;

/// What a surface shows. A `game` surface may present with async flips without a
/// tearing-control object (`State::prepare_present`), and a `photo` or `video` surface does not
/// turn on adaptive sync (`backend/kms/draw.rs`).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum ContentKind {
    #[default]
    None,
    Photo,
    Video,
    Game,
}

impl ContentKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Photo => "photo",
            Self::Video => "video",
            Self::Game => "game",
        }
    }
}

impl From<content::Type> for ContentKind {
    fn from(kind: content::Type) -> Self {
        match kind {
            content::Type::Photo => Self::Photo,
            content::Type::Video => Self::Video,
            content::Type::Game => Self::Game,
            _ => Self::None,
        }
    }
}

/// Whether the client wants its frames shown without waiting for the display.
#[derive(Default)]
pub struct Tearing {
    pub(crate) active: bool,
    pub pending: Option<bool>,
    pub cached: Option<bool>,
    pub current: bool,
}

impl Tearing {
    /// The client has a tearing-control object and so decides by itself.
    pub fn requested(&self) -> bool {
        self.active
    }

    pub fn commit_slot(&mut self, subsurface: bool) -> &mut Option<bool> {
        if subsurface {
            &mut self.cached
        } else {
            &mut self.pending
        }
    }
}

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
