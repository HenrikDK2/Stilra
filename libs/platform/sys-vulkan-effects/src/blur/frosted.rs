//! A client bound to one backdrop, viewport and recording. Per-piece
//! scissors may vary, while the texture stays borrowed by the active pass.
use super::super::texture::Texture;
use super::{Area, Blurred, Error, Handle, Paint, Result};
use crate::prelude::*;

pub struct FrostedClient<'paint, 'canvas> {
    paint: &'paint mut Paint<'canvas>,
    blurred: Blurred,
    id: u32,
    client: Handle,
    viewport: Area,
}

impl FrostedClient<'_, '_> {
    /// Paint once before the replacement pieces when the client has gaps.
    #[inline]
    pub fn blit_client(&mut self, clip: Area) -> Result<()> {
        self.paint.blit(self.id, self.viewport, clip, 1.0)
    }

    /// Replace the scissor with the reconstructed backdrop and client.
    #[inline]
    pub fn replace_piece(&mut self, clip: Area) -> Result<()> {
        self.blend_piece(clip, 1.0, 1.0)
    }

    /// Fade the reconstructed backdrop and client together over the scene.
    #[inline]
    pub fn blend_piece(&mut self, clip: Area, opacity: f32, client_opacity: f32) -> Result<()> {
        self.paint.set_area(self.viewport, clip)?;
        self.paint
            .reconstruct(&self.blurred, Some((self.client, opacity, client_opacity)))
    }
}

/// `Paint` methods of this module.
pub trait PaintFrosted<'canvas> {
    fn frost_source(&self, blurred: &Blurred, id: u32) -> Option<&Texture>;

    /// The fused shader accepts only plain uploaded RGBA textures with no
    /// extra opacity, color transform, external binding or explicit frost.
    fn can_frost(&self, blurred: &Blurred, id: u32) -> bool;

    /// Borrow this paint pass for a series of pieces from the same
    /// full-opacity client. Unsupported inputs return None before drawing.
    fn frosted_client(
        &mut self,
        blurred: &Blurred,
        id: u32,
        viewport: Area,
    ) -> Option<FrostedClient<'_, 'canvas>>;

    /// Draw one piece with the same viewport as blit, even for partial damage.
    fn frosted(&mut self, blurred: &Blurred, id: u32, viewport: Area, clip: Area) -> Result<()>;
}

impl<'canvas> PaintFrosted<'canvas> for Paint<'canvas> {
    fn frost_source(&self, blurred: &Blurred, id: u32) -> Option<&Texture> {
        if !blurred.spec.smooth
            || blurred.spec.scale != 4
            || blurred.spec.frost != 0
            || self.canvas.dmabufs.binding(id).is_some()
        {
            return None;
        }
        self.canvas.textures.get(&id).map(AsRef::as_ref)
    }

    #[inline]
    fn can_frost(&self, blurred: &Blurred, id: u32) -> bool {
        self.frost_source(blurred, id).is_some()
    }

    fn frosted_client(
        &mut self,
        blurred: &Blurred,
        id: u32,
        viewport: Area,
    ) -> Option<FrostedClient<'_, 'canvas>> {
        let client = self.frost_source(blurred, id)?.set(self.canvas.recording);
        Some(FrostedClient {
            paint: self,
            blurred: *blurred,
            id,
            client,
            viewport,
        })
    }

    #[inline]
    fn frosted(&mut self, blurred: &Blurred, id: u32, viewport: Area, clip: Area) -> Result<()> {
        self.frosted_client(blurred, id, viewport)
            .ok_or_else(|| Error::other("unsupported frosted surface"))?
            .replace_piece(clip)
    }
}
