//! Snapshots of closed windows: the last buffer, kept only while it animates.

use super::Clock;
use crate::{Surface, picture::Picture};
use wm_core_api::{layout::Rect, pixels::PixelStorage};
use wm_view_model::animation_path::{Visual, ZOOM, zoom};

/// A closed window's last buffer and where it was drawn.
pub struct Ghost {
    /// Id of the closed surface, for tracing.
    pub id: u32,
    pub snapshot: u32,
    pub clock: Clock,
    pub start: Visual,
    /// The renderer holds the image; `pixels` is empty.
    pub textured: bool,
    pub pixels: PixelStorage,
    pub solid: Option<[u8; 4]>,
    pub solid_rows: Vec<Option<[u8; 4]>>,
    pub width: i32,
    pub height: i32,
    pub alpha: bool,
    pub multiplier: u32,
    pub opacity: u8,
    pub buffer: Rect,
    pub content: Rect,
    pub border: Option<[u8; 4]>,
    pub outline: crate::Outline,
    /// Rectangle drawn by the latest frame.
    pub drawn: Option<Visual>,
}

impl Ghost {
    /// Takes the pixels of a closing surface; the surface itself goes at once.
    pub fn take(
        surface: &mut Surface,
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

    pub fn visual(&self, progress: f32) -> Visual {
        Visual {
            tile: zoom(self.start.tile, 1. + (ZOOM - 1.) * progress),
            opacity: (f32::from(self.start.opacity) * (1. - progress)).round() as u8,
            ..self.start
        }
    }

    pub fn opacity(&self, animation: f32) -> f32 {
        animation * f32::from(self.opacity) / 100. * (self.multiplier as f32 / u32::MAX as f32)
    }

    pub fn picture(&self) -> Picture<'_> {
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
