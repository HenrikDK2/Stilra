//! Sources for a cached blur. A single opaque, unscaled texture can supply
//! exactly the clipped texels a layer would hold, without a render pass.
use super::super::constants::VK_FORMAT_B8G8R8A8_UNORM;
use super::{Area, BlurSpec, Handle, LayerImage, Result, Uploads};
use crate::prelude::*;

pub enum Input<'a> {
    Layer(&'a LayerImage),
    Texture {
        set: Handle,
        area: Area,
        offset: [i32; 2],
    },
}

/// `Uploads` methods of this module.
pub trait UploadsInput {
    /// Blurs `layer` into the cells of cache `id` that reconstructing output
    /// `target` reads; the layer covers `target` as for `blur`.
    fn blur_into(&mut self, id: u32, layer: LayerImage, target: Area, spec: BlurSpec)
    -> Result<()>;

    /// Like `blur_into` for a layer consisting solely of a fully opaque
    /// blit of `texture` to `image`, clipped to `source`. Returns false
    /// without writing if the normal layer path is required.
    fn blur_opaque_into(
        &mut self,
        id: u32,
        source_image: (u32, Area),
        source: Area,
        target: Area,
        spec: BlurSpec,
    ) -> Result<bool>;
}

impl UploadsInput for Uploads<'_> {
    #[inline]
    fn blur_into(
        &mut self,
        id: u32,
        layer: LayerImage,
        target: Area,
        spec: BlurSpec,
    ) -> Result<()> {
        layer.source(&self.canvas.effects)?;
        self.write_cache(id, Input::Layer(&layer), target, spec)?;
        self.canvas.effects.recycle(layer.image());
        Ok(())
    }

    fn blur_opaque_into(
        &mut self,
        id: u32,
        (texture, image): (u32, Area),
        source: Area,
        target: Area,
        spec: BlurSpec,
    ) -> Result<bool> {
        if !spec.smooth
            || spec.scale != 4
            || self.canvas.hdr_params.is_some()
            || self.canvas.dmabufs.binding(texture).is_some()
        {
            return Ok(false);
        }
        let Some(texture) = self.canvas.textures.get(&texture) else {
            return Ok(false);
        };

        // Match the exact layer format. Higher precision sources would
        // otherwise bypass the 8-bit conversion of the intermediate blit.
        if texture.linear()
            || texture.format() != VK_FORMAT_B8G8R8A8_UNORM
            || texture.size() != [image.width, image.height]
            || texture.has_alpha()
        {
            return Ok(false);
        }
        let Some(offset) = offset(image, source) else {
            return Ok(false);
        };
        let input = Input::Texture {
            set: texture.set(self.canvas.recording),
            area: source,
            offset,
        };
        self.write_cache(id, input, target, spec)?;
        Ok(true)
    }
}

fn offset(image: Area, source: Area) -> Option<[i32; 2]> {
    let x = source.x.checked_sub(image.x)?;
    let y = source.y.checked_sub(image.y)?;
    (x >= 0
        && y >= 0
        && source.width > 0
        && source.height > 0
        && x as u32 <= image.width.checked_sub(source.width)?
        && y as u32 <= image.height.checked_sub(source.height)?)
    .then_some([x, y])
}
