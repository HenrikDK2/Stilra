//! Payload types that trace events carry, shared with the compositor paths that build them.

use std::fmt;
use stilra_color::Transfer;
use wayland_protocols::wp::{
    color_management::v1::server::wp_color_manager_v1::Primaries as P,
    content_type::v1::server::wp_content_type_v1 as content,
};
use wm_buffer::representation::{AlphaMode, Coefficients, Range, SurfaceRepresentation};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PresentPath {
    Compose,
    Direct,
    /// A shm frame copied into a KMS dumb buffer.
    DirectCopy,
}

#[derive(Clone, Copy)]
pub struct VulkanStages {
    pub upload: u64,
    pub blur: u64,
    pub draw: u64,
    pub submit: u64,
    pub fence_export: u64,
    pub wait: u64,
}

pub struct ColorChange(pub u32, pub Option<P>, pub Transfer, pub f32);

impl fmt::Display for ColorChange {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let p = match self.1 {
            Some(P::Srgb) => "srgb",
            Some(P::Bt2020) => "bt2020",
            Some(P::DisplayP3) => "display-p3",
            _ => "custom",
        };

        let t = match self.2 {
            Transfer::Gamma22 => "gamma22",
            Transfer::Pq => "pq",
            Transfer::Hlg => "hlg",
            Transfer::Srgb => "srgb",
            Transfer::Linear => "ext_linear",
        };

        write!(
            out,
            "color surface={} primaries={p} tf={t} max={}",
            self.0, self.3
        )
    }
}

pub struct RepresentationChange(pub u32, pub SurfaceRepresentation);

impl fmt::Display for RepresentationChange {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self(id, r) = self;

        let alpha = match r.alpha_mode {
            AlphaMode::PremultipliedElectrical => "premultiplied-electrical",
            AlphaMode::Straight => "straight",
            _ => unreachable!(),
        };

        let coefficients = match r.coefficients {
            Coefficients::Identity => "identity",
            Coefficients::Bt601 => "bt601",
            Coefficients::Bt709 => "bt709",
            Coefficients::Bt2020 => "bt2020",
            _ => unreachable!(),
        };

        let range = match r.range {
            Range::Full => "full",
            Range::Limited => "limited",
            _ => unreachable!(),
        };

        write!(
            out,
            "color-repr surface={id} alpha={alpha} coeffs={coefficients} range={range}"
        )
    }
}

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
    #[inline]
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
    #[inline]
    fn from(kind: content::Type) -> Self {
        match kind {
            content::Type::Photo => Self::Photo,
            content::Type::Video => Self::Video,
            content::Type::Game => Self::Game,
            _ => Self::None,
        }
    }
}
