//! The public recording phase of a canvas, inside its render pass.

use super::*;
use stilra_sys_vulkan_effects::prelude::*;
use stilra_sys_vulkan_hdr::prelude::*;

/// Recording access to a canvas inside its render pass.
#[repr(transparent)]
pub struct Paint<'a>(pub(super) inner::Paint<'a>);

impl<'a> Paint<'a> {
    pub(super) fn wrap_ref<'p>(paint: &'p inner::Paint<'a>) -> &'p Self {
        // SAFETY: `Self` is a transparent wrapper of `inner::Paint`, and the
        // returned reference keeps the lifetime of the argument.
        unsafe { &*std::ptr::from_ref(paint).cast::<Self>() }
    }

    pub(super) fn wrap_mut<'p>(paint: &'p mut inner::Paint<'a>) -> &'p mut Self {
        // SAFETY: as in `wrap_ref`; the unique borrow moves to the result.
        unsafe { &mut *std::ptr::from_mut(paint).cast::<Self>() }
    }
}

impl<'a> Paint<'a> {
    /// Draws the reconstructed, frosted backdrop of `blurred` into `clip`,
    /// replacing what lies there.
    #[inline]
    pub fn blurred(&mut self, blurred: &Blurred, clip: Area) -> Result<()> {
        self.0.blurred(blurred, clip)
    }

    /// The fused shader accepts only plain uploaded RGBA textures with no
    /// extra opacity, color transform, external binding or explicit frost.
    #[inline]
    pub fn can_frost(&self, blurred: &Blurred, id: u32) -> bool {
        self.0.can_frost(blurred, id)
    }

    /// Borrow this paint pass for a series of pieces from the same
    /// full-opacity client. Unsupported inputs return None before drawing.
    #[inline]
    pub fn frosted_client(
        &mut self,
        blurred: &Blurred,
        id: u32,
        viewport: Area,
    ) -> Option<FrostedClient<'_, 'a>> {
        self.0
            .frosted_client(blurred, id, viewport)
            .map(FrostedClient)
    }

    /// Draw one piece with the same viewport as blit, even for partial damage.
    #[inline]
    pub fn frosted(
        &mut self,
        blurred: &Blurred,
        id: u32,
        viewport: Area,
        clip: Area,
    ) -> Result<()> {
        self.0.frosted(blurred, id, viewport, clip)
    }

    #[inline]
    pub fn submit(self) -> Result<OwnedFd> {
        self.0.submit()
    }

    /// Fills `area` with `rgba`, blended as premultiplied alpha.
    #[inline]
    pub fn fill(&mut self, area: Area, rgba: [f32; 4]) -> Result<()> {
        self.0.fill(area, rgba)
    }

    /// Overwrite a rectangle on either an SDR or a PQ color attachment.
    #[inline]
    pub fn overwrite(&mut self, area: Area, color: [f32; 4]) -> Result<()> {
        self.0.overwrite(area, color)
    }

    /// Submit and draw display decorations after recording the clean scene: `shade`
    /// fills blend premultiplied colors over it, then `overlay` rects overwrite it.
    /// The caller must repaint all previously decorated pixels before submitting.
    #[inline]
    pub fn submit_with_overlay(
        self,
        shade: &[(Area, [f32; 4])],
        overlay: impl Iterator<Item = (Area, [f32; 4])>,
    ) -> Result<std::os::fd::OwnedFd> {
        self.0.submit_with_overlay(shade, overlay)
    }

    /// Unified Gamma 2.2 HDR scene parameters when painting into `hdr_scene` or `HdrLayer`.
    #[inline]
    pub fn hdr_scene_params(&self) -> Option<HdrSceneParams> {
        self.0.hdr_scene_params()
    }

    /// Fills `area` with premultiplied SDR Gamma 2.2 `rgba`, converting into Gamma 2.2 `H`
    /// automatically when painting in `HdrScene` mode.
    #[inline]
    pub fn fill_sdr(&mut self, area: Area, rgba: [f32; 4]) -> Result<()> {
        self.0.fill_sdr(area, rgba)
    }

    /// Draws any color-managed or HDR surface (PQ, HLG, scRGB, P3, sRGB, 10-bit, Y'CbCr)
    /// directly into the active unified 10-bpc Gamma 2.2 HDR pass.
    #[inline]
    pub fn color_quad(&mut self, id: u32, quad: ColorQuad<'_>) -> Result<()> {
        self.0.color_quad(id, quad)
    }

    /// Ends the unified Gamma 2.2 HDR scene pass, converts clean captures when active,
    /// PQ-encodes `damage` via `ENCODE_HDR` or `ICC_HDR`, applies any `post_capture`
    /// display-only overlays, and submits the frame.
    #[inline]
    pub fn submit_hdr_scene(
        self,
        damage: impl IntoIterator<Item = Area>,
        submit: HdrSceneSubmit<'_>,
    ) -> Result<OwnedFd> {
        self.0.submit_hdr_scene(damage, submit)
    }

    /// Ends the SDR scene pass and begins the light pass.
    #[inline]
    pub fn light(self) -> Result<Light<'a>> {
        self.0.light().map(Light)
    }

    /// Like `light`, but every draw writes PQ codes directly, skipping the light
    /// image: sources must be opaque, `submit` takes no ICC cube and no `shown`
    /// sprite over codes.
    #[inline]
    pub fn light_encoded(self) -> Result<Light<'a>> {
        self.0.light_encoded().map(Light)
    }

    /// Whether a plain, full-opacity blit of this binding replaces every
    /// destination pixel. Match the opaque pipeline selection in `resolve_quad`.
    #[inline]
    pub fn opaque_blit(&self, id: u32) -> bool {
        self.0.opaque_blit(id)
    }

    /// Draws texture `id` into `viewport`, clipped to `scissor`, at `opacity`.
    #[inline]
    pub fn blit(&mut self, id: u32, viewport: Area, scissor: Area, opacity: f32) -> Result<()> {
        self.0.blit(id, viewport, scissor, opacity)
    }

    /// Repeat the nearest edge texels into a strip outside the placed image.
    #[inline]
    pub fn extend_edge(&mut self, id: u32, image: Area, strip: Area, opacity: f32) -> Result<()> {
        self.0.extend_edge(id, image, strip, opacity)
    }

    /// Composites a finished frame layer over the current destination at its recorded position.
    #[inline]
    pub fn layer_image(&mut self, layer: &LayerImage, clip: Area, opacity: f32) -> Result<()> {
        self.0.layer_image(layer, clip, opacity)
    }

    /// Draws texture `id` with the rounded corners and border described by `style`.
    /// In unified HDR scene mode, `style.border` must be premultiplied Gamma 2.2 `H`.
    #[inline]
    pub fn rounded(
        &mut self,
        id: u32,
        viewport: Area,
        scissor: Area,
        style: shaders::Rounded,
    ) -> Result<()> {
        self.0.rounded(id, viewport, scissor, style)
    }

    /// End a scene interval, optionally attributing it to a surface.
    #[inline]
    pub fn gpu_boundary(&mut self, stage: &'static str, surface: u32) {
        self.0.gpu_boundary(stage, surface)
    }
}
