//! Snapshots of closed windows: the last buffer, kept only while it animates.

use super::{
    Clock, Visual,
    path::{ZOOM, zoom},
};
use crate::{render::animated::Picture, state::PixelStorage};
use wm_core::layout::Rect;

/// A closed window's last buffer and where it was drawn.
pub(crate) struct Ghost {
    /// Id of the closed surface, for tracing.
    pub id: u32,
    pub snapshot: u32,
    pub(super) clock: Clock,
    start: Visual,
    /// The renderer holds the image; `pixels` is empty.
    pub textured: bool,
    pixels: PixelStorage,
    solid: Option<[u8; 4]>,
    solid_rows: Vec<Option<[u8; 4]>>,
    width: i32,
    height: i32,
    alpha: bool,
    multiplier: u32,
    opacity: u8,
    buffer: Rect,
    content: Rect,
    border: Option<[u8; 4]>,
    outline: crate::render::outline::Outline,
    /// Rectangle drawn by the latest frame.
    pub drawn: Option<super::Visual>,
}

impl Ghost {
    /// Takes the pixels of a closing surface; the surface itself goes at once.
    pub(super) fn take(
        surface: &mut crate::state::Surface,
        clock: Clock,
        start: Visual,
        snapshot: u32,
        textured: bool,
        effects: bool,
    ) -> Self {
        stilra_trace::profile::instant!(
            "snapshot-storage",
            [surface.id.into(), surface.image.pixels.len() as u64, 1, 0]
        );
        let Picture {
            buffer,
            content,
            border,
            outline,
            multiplier,
            ..
        } = Picture::of(surface, start.base);
        Self {
            id: surface.id,
            snapshot,
            clock,
            start,
            textured,
            pixels: std::mem::take(&mut surface.image.pixels),
            solid: surface.image.solid_pixel,
            solid_rows: std::mem::take(&mut surface.image.solid_rows),
            width: surface.image.w,
            height: surface.image.h,
            alpha: surface.image.alpha,
            multiplier: if effects { multiplier } else { u32::MAX },
            opacity: if effects {
                surface.material.effects.opacity
            } else {
                100
            },
            buffer,
            content,
            border,
            outline,
            drawn: Some(start),
        }
    }

    pub(super) fn visual(&self, progress: f32) -> Visual {
        Visual {
            tile: zoom(self.start.tile, 1. + (ZOOM - 1.) * progress),
            opacity: (f32::from(self.start.opacity) * (1. - progress)).round() as u8,
            ..self.start
        }
    }

    pub(crate) fn opacity(&self, animation: f32) -> f32 {
        animation * f32::from(self.opacity) / 100. * (self.multiplier as f32 / u32::MAX as f32)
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
