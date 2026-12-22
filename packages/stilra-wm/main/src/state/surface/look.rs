//! How a surface is drawn: border, handle, effects and the client's colour hints.

use crate::handlers::staged::Staged;
use wm_core::config::{Effects, Outline};

/// Border and focus indicator.
pub(crate) struct Decoration {
    pub(crate) border: bool,
    pub(crate) tiled_outline: bool,
    pub(crate) corners: crate::render::outline::Corners,
    /// Inputs `corners` was detected from (alpha windows and popups).
    pub(crate) corner_key: Option<crate::render::corner_key::CornerKey>,
    /// Border colors from config and app rules.
    pub(crate) outline: Outline,
    /// Border color drawn now (straight RGBA); fades between the outline colors.
    pub(crate) border_color: [u8; 4],
    pub(crate) indicator: FocusIndicator,
    /// Scale of the output, including when X11 buffer units differ.
    pub(crate) scale: crate::scale::Scale,
}

/// How the window with the keyboard focus is marked.
pub(crate) struct FocusIndicator {
    /// This window is marked when active (set by arrange).
    pub(crate) marked: bool,
    /// The mark is the top-center handle rather than the outline.
    pub(crate) handle: bool,
    /// Handle bar color drawn now (straight RGBA, alpha 0 when hidden).
    pub(crate) handle_color: [u8; 4],
}

/// Blur, glass and shadow: what the client and the config ask for, and what is drawn.
#[derive(Default)]
pub(crate) struct Material {
    pub(crate) blur: crate::effects::BackgroundBlur,
    pub(crate) backdrop: crate::effects::Backdrop,
    pub(crate) settings: Effects,
    pub(crate) effects: Effects,
    pub(crate) force_opaque: bool,
}

/// What the client says about its content: colours, transparency, kind and tearing.
pub(crate) struct ContentHints {
    pub(crate) representation:
        Option<Box<crate::handlers::color_representation::RepresentationState>>,
    pub(crate) color: Option<Box<crate::handlers::color_management::SurfaceColor>>,
    pub(crate) alpha_modifier: Staged<u32>,
    pub(crate) content_type: Staged<crate::handlers::content_type::Kind>,
    pub(crate) tearing: crate::handlers::tearing_control::Hints,
}

impl Default for ContentHints {
    fn default() -> Self {
        Self {
            representation: None,
            color: None,
            alpha_modifier: Staged::new(crate::handlers::alpha_modifier::OPAQUE),
            content_type: Staged::new(Default::default()),
            tearing: Default::default(),
        }
    }
}
