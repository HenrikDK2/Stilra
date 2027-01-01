//! Render targets and GPU conversions of an upload phase.

use super::*;

impl<'a> Uploads<'a> {
    /// Begins the untuned scene pass into the scene image, for an HDR output beside
    /// tuned SDR outputs: `Paint::light` then samples the scene image.
    #[inline]
    pub fn scene(self) -> Result<Paint<'a>> {
        self.0.scene().map(Paint)
    }

    /// Makes `id` a render target of `width` × `height` texels for `convert`.
    /// Returns true when it replaced the texture, whose texels are then undefined.
    #[inline]
    pub fn shadow_target(&mut self, id: u32, width: u32, height: u32) -> Result<bool> {
        self.0.shadow_target(id, width, height)
    }

    /// Prepare a BGRA render target for a direct upload of prefiltered pixels.
    /// The caller writes the complete physical image before submission. Record
    /// the source size for pending native commits read back before the next draw.
    #[inline]
    pub fn downscale_target(
        &mut self,
        id: u32,
        buffer: (u32, u32),
        physical: (u32, u32),
    ) -> Result<()> {
        self.0.downscale_target(id, buffer, physical)
    }

    /// Frees render target `id` (`shadow_target`), whose shadow nothing shows.
    /// Other textures of `id` stay.
    #[inline]
    pub fn release_shadow_target(&mut self, id: u32) {
        self.0.release_shadow_target(id)
    }

    /// Overwrites render target `target` (`shadow_target`) with `source`, a
    /// dma-buf this frame samples or an uploaded texture, converted by SHADOW
    /// with `transform` and stretched over the whole target.
    #[inline]
    pub fn convert(&mut self, source: u32, target: u32, transform: &shaders::Color) -> Result<()> {
        self.0.convert(source, target, transform)
    }

    /// Like `convert`, with `source` stretched over `area` of the target, which must cover
    /// it all (`None`: exactly) and clips it.
    #[inline]
    pub fn convert_in(
        &mut self,
        source: u32,
        target: u32,
        area: Option<Area>,
        transform: &shaders::Color,
    ) -> Result<()> {
        self.0.convert_in(source, target, area, transform)
    }

    /// Copies `rect` of texture `id` on the GPU straight from `source`, whose rows
    /// start `offset` bytes in and lie `stride` bytes apart. Returns false, recording
    /// nothing, when the destination is missing or the layout cannot be copied.
    #[inline]
    pub fn write_shm(
        &mut self,
        id: u32,
        rect: Area,
        source: &ShmSource,
        offset: usize,
        stride: usize,
    ) -> Result<bool> {
        self.0.write_shm(id, rect, source, offset, stride)
    }
}
