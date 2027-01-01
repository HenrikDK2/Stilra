//! How a surface is drawn: border, handle, effects and the client's colour hints.

pub(crate) use wm_commit_model::content_hints::ContentHints;
use wm_core::config::{Effects, Outline};
pub(crate) use wm_surface_model::regions::FocusIndicator;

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

/// Blur, glass and shadow: what the client and the config ask for, and what is drawn.
#[derive(Default)]
pub(crate) struct Material {
    pub(crate) blur: crate::effects::BackgroundBlur,
    pub(crate) backdrop: crate::effects::Backdrop,
    pub(crate) settings: Effects,
    pub(crate) effects: Effects,
    pub(crate) force_opaque: bool,
}
