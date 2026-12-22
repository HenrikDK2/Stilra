//! Snapshots of closed windows: the last buffer, kept only while it animates.

use super::{Clock, path::Path};
use crate::{render::animated::Picture, state::PixelStorage};
use wm_core::layout::Rect;

/// A closed window's last buffer and where it was drawn.
pub(crate) struct Ghost {
    /// Id of the closed surface, for tracing.
    pub id: u32,
    pub(super) clock: Clock,
    pub(super) path: Path,
    /// The renderer holds the image; `pixels` is empty.
    pub textured: bool,
    pixels: PixelStorage,
    solid: Option<[u8; 4]>,
    solid_rows: Vec<Option<[u8; 4]>>,
    width: i32,
    height: i32,
    alpha: bool,
    multiplier: u32,
    buffer: Rect,
    content: Rect,
    border: Option<[u8; 4]>,
    outline: crate::render::outline::Outline,
    /// Rectangle drawn by the latest frame.
    pub drawn: Option<super::Visual>,
}

impl Ghost {
    /// Takes the pixels of a closing surface; the surface itself goes at once.
    pub(super) fn take(surface: &mut crate::state::Surface, clock: Clock, path: Path) -> Self {
        stilra_trace::profile::instant!(
            "snapshot-storage",
            [surface.id.into(), surface.image.pixels.len() as u64, 1, 0]
        );
        Self {
            id: surface.id,
            clock,
            path,
            textured: false,
            pixels: std::mem::take(&mut surface.image.pixels),
            solid: surface.image.solid_pixel,
            solid_rows: std::mem::take(&mut surface.image.solid_rows),
            width: surface.image.w,
            height: surface.image.h,
            alpha: surface.image.alpha,
            multiplier: surface.hints.alpha_modifier.current(),
            buffer: surface.buffer_rect(),
            content: surface.content(),
            border: surface
                .decoration
                .border
                .then_some(surface.decoration.border_color),
            outline: crate::render::outline::Outline::for_surface(
                surface,
                surface.rect.unwrap_or_default(),
            ),
            drawn: None,
        }
    }

    /// A closing surface whose image is already a texture of the renderer.
    pub(super) fn textured(surface: &mut crate::state::Surface, clock: Clock, path: Path) -> Self {
        let mut ghost = Self::take(surface, clock, path);
        ghost.textured = true;

        ghost
    }

    pub(crate) fn picture(&self) -> Picture<'_> {
        Picture {
            pixels: &self.pixels,
            solid: self.solid,
            solid_rows: &self.solid_rows,
            width: self.width,
            height: self.height,
            alpha: self.alpha,
            multiplier: self.multiplier,
            buffer: self.buffer,
            content: self.content,
            border: self.border,
            outline: self.outline,
        }
    }
}

impl Drop for Ghost {
    fn drop(&mut self) {
        stilra_trace::profile::instant!(
            "snapshot-storage",
            [self.id.into(), self.pixels.len() as u64, 0, 0]
        );
    }
}
