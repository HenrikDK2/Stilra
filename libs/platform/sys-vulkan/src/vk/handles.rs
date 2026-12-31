//! The public handles borrowed from a paint: effect layers, light and frosted clients.

use super::*;

/// An offscreen paint pass in output coordinates. Draw with `Paint`
/// methods, then `finish` to sample it.
pub struct Layer<'a>(pub(super) inner::Layer<'a>);

impl<'a> std::ops::Deref for Layer<'a> {
    type Target = Paint<'a>;

    #[inline]
    fn deref(&self) -> &Paint<'a> {
        Paint::wrap_ref(&self.0.paint)
    }
}

impl std::ops::DerefMut for Layer<'_> {
    #[inline]
    fn deref_mut(&mut self) -> &mut Self::Target {
        Paint::wrap_mut(&mut self.0.paint)
    }
}

/// Recording into the light image of the HDR output stage. Convert the SDR
/// frame under every damaged rect first, then draw HDR surfaces bottom to top.
pub struct Light<'a>(pub(super) inner::Light<'a>);

/// A client bound to one backdrop, viewport and recording. Per-piece
/// scissors may vary, while the texture stays borrowed by the active pass.
pub struct FrostedClient<'paint, 'canvas>(pub(super) inner::FrostedClient<'paint, 'canvas>);

impl<'a> Layer<'a> {
    /// Ends the pass and makes the layer readable by later passes.
    #[inline]
    pub fn finish(self) -> LayerImage {
        self.0.finish()
    }
}

impl<'a> Light<'a> {
    /// Ends the light pass, PQ-encodes `damage`, records captures, draws the
    /// display-only `shown` codes (`frame` converts the SDR frame) and the
    /// `overlay` rects, and submits the frame. Encoded light already wrote the
    /// codes of `damage`.
    #[inline]
    pub fn submit(
        self,
        damage: impl IntoIterator<Item = Area>,
        icc: Option<(u32, &shaders::Color)>,
        frame_shown: (&shaders::Color, &[Shown]),
        overlay: impl Iterator<Item = (Area, [f32; 4])>,
    ) -> Result<OwnedFd> {
        self.0.submit(damage, icc, frame_shown, overlay)
    }

    /// Replaces the light inside `clip` with the SDR frame converted by `transform`.
    #[inline]
    pub fn frame(&mut self, clip: Area, transform: &shaders::Color) -> Result<()> {
        self.0.frame(clip, transform)
    }

    /// Draws texture `id`, or the dma-buf this frame samples as `id`
    /// (`Uploads::dmabuf`), stretched over `viewport`, clipped to `clip`,
    /// converted by `transform` and blended over the light by its coverage.
    #[inline]
    pub fn texture(
        &mut self,
        id: u32,
        viewport: Area,
        clip: Area,
        transform: &shaders::Color,
    ) -> Result<()> {
        self.0.texture(id, viewport, clip, transform)
    }

    /// After the code pass and the capture copy, for SDR outputs: shades the tuning
    /// damage from the scene image through its LUT and transform (requires
    /// `Uploads::scene`), then blends the display-only `shade` over the target.
    #[inline]
    pub fn tune(
        &mut self,
        tuning: Option<(u32, Color, &[Area])>,
        shade: &[(Area, [f32; 4])],
    ) -> Result<()> {
        self.0.tune(tuning, shade)
    }
}

impl<'paint, 'canvas> FrostedClient<'paint, 'canvas> {
    /// Paint once before the replacement pieces when the client has gaps.
    #[inline]
    pub fn blit_client(&mut self, clip: Area) -> Result<()> {
        self.0.blit_client(clip)
    }

    /// Replace the scissor with the reconstructed backdrop and client.
    #[inline]
    pub fn replace_piece(&mut self, clip: Area) -> Result<()> {
        self.0.replace_piece(clip)
    }

    /// Fade the reconstructed backdrop and client together over the scene.
    #[inline]
    pub fn blend_piece(&mut self, clip: Area, opacity: f32, client_opacity: f32) -> Result<()> {
        self.0.blend_piece(clip, opacity, client_opacity)
    }
}
