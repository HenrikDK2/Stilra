//! How a surface is drawn: border, handle, rounded corners and effects, as the
//! compositor stores them. The detection that reads a surface's pixels stays with
//! the compositor.

use crate::regions::FocusIndicator;
use wm_core_api::layout::Rect;
use wm_output::scale::{Scale, surface::Placement};
use wm_settings::config::{Effects, Outline};

/// Border and focus indicator.
pub struct Decoration {
    pub border: bool,
    pub tiled_outline: bool,
    pub corners: Corners,
    /// Inputs `corners` was detected from (alpha windows and popups).
    pub corner_key: Option<CornerKey>,
    /// Border colors from config and app rules.
    pub outline: Outline,
    /// Border color drawn now (straight RGBA); fades between the outline colors.
    pub border_color: [u8; 4],
    pub indicator: FocusIndicator,
    /// Scale of the output, including when X11 buffer units differ.
    pub scale: Scale,
}

/// Blur, glass and shadow: what the client and the config ask for, and what is drawn.
#[derive(Default)]
pub struct Material {
    pub blur: wm_effects::BackgroundBlur,
    pub backdrop: Backdrop,
    pub settings: Effects,
    pub effects: Effects,
    pub force_opaque: bool,
}

/// Only client-requested regions on native Stilra surfaces opt into a
/// specialized backdrop. Explicit window rules keep sampling the normal scene.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Backdrop {
    #[default]
    Scene,
    Smooth,
    Window,
}

impl Backdrop {
    #[inline]
    pub fn smooth(self) -> bool {
        matches!(self, Self::Smooth | Self::Window)
    }

    #[inline]
    pub fn full_window(self) -> bool {
        self == Self::Window
    }
}

/// Inputs of one corner detection.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CornerKey {
    pub geometry: Rect,
    pub image: (i32, i32),
    pub placement: Option<Placement>,
    /// Alpha of the corner blocks; None when no buffer was read for the current content.
    pub alpha: Option<u64>,
}

impl CornerKey {
    /// Same geometry and placement: an unchanged image has unchanged corners.
    #[inline]
    pub fn same_shape(&self, other: &Self) -> bool {
        (self.geometry, self.image, self.placement)
            == (other.geometry, other.image, other.placement)
    }

    #[must_use]
    #[inline]
    pub fn with_alpha_of(mut self, other: &Self) -> Self {
        self.alpha = other.alpha;
        self
    }

    #[inline]
    pub fn alpha_known(&self) -> bool {
        self.alpha.is_some()
    }
}

/// Radius at each corner of the committed client geometry, clockwise from top left.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Corners([i32; 4]);

impl Corners {
    /// The image pixels `(column, row)` each corner's detection reads: `limit + 1`
    /// square from each geometry corner inward, clockwise from top left.
    #[inline]
    pub fn probe_blocks(geometry: Rect, limit: i32) -> [Rect; 4] {
        let (left, top) = (geometry.x, geometry.y);
        let right = geometry.x + geometry.w - 1 - limit;
        let bottom = geometry.y + geometry.h - 1 - limit;
        let side = limit + 1;

        [
            Rect::new(left, top, side, side),
            Rect::new(right, top, side, side),
            Rect::new(right, bottom, side, side),
            Rect::new(left, bottom, side, side),
        ]
    }

    /// Radii from `alpha(column, row)` of image pixels inside `probe_blocks`.
    pub fn detect(geometry: Rect, limit: i32, alpha: impl Fn(i32, i32) -> u8) -> Self {
        let ends = [
            (geometry.x, geometry.y, 1, 1),
            (geometry.x + geometry.w - 1, geometry.y, -1, 1),
            (
                geometry.x + geometry.w - 1,
                geometry.y + geometry.h - 1,
                -1,
                -1,
            ),
            (geometry.x, geometry.y + geometry.h - 1, 1, -1),
        ];

        Self(ends.map(|(x, y, dx, dy)| {
            let alpha = |i, j| alpha(x + dx * i, y + dy * j);

            let edge = alpha(limit, 0).min(alpha(0, limit));
            let threshold = edge / 2;

            if edge < 32 || alpha(0, 0) >= threshold {
                return 0;
            }

            // A quarter circle crosses the inset diagonal at r * (1 - 1/sqrt(2)).
            (1..=limit / 3 + 1)
                .find(|&d| alpha(d, d) >= threshold)
                .map_or(0, |d| ((d * 341 + 50) / 100).min(limit))
        }))
    }

    #[inline]
    pub fn rounded(self) -> bool {
        self.0 != [0; 4]
    }

    #[inline]
    pub fn radius(self) -> i32 {
        self.0.into_iter().max().unwrap_or(0)
    }

    #[inline]
    pub fn scaled(self, base: Rect, tile: Rect) -> Self {
        if !self.rounded() || base.w <= 0 || base.h <= 0 {
            return self;
        }

        Self(self.0.map(|radius| {
            let radius = i64::from(radius);
            (radius * i64::from(tile.w) / i64::from(base.w))
                .min(radius * i64::from(tile.h) / i64::from(base.h)) as i32
        }))
    }

    #[inline]
    pub fn radii(self) -> [i32; 4] {
        self.0
    }
}
