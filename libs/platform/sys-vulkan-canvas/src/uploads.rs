//! The public upload phase of a canvas frame.

mod targets;

use super::*;
use stilra_sys_vulkan_commit::prelude::*;
use stilra_sys_vulkan_effects::prelude::*;
use stilra_sys_vulkan_hdr::prelude::*;

/// Upload phase of a canvas frame: create textures and record their pixel copies.
#[repr(transparent)]
pub struct Uploads<'a>(pub(super) inner::Uploads<'a>);

impl<'a> Uploads<'a> {
    fn wrap_mut<'u>(uploads: &'u mut inner::Uploads<'a>) -> &'u mut Self {
        // SAFETY: `Self` is a transparent wrapper of `inner::Uploads`, and the
        // unique borrow moves to the result.
        unsafe { &mut *std::ptr::from_mut(uploads).cast::<Self>() }
    }
}

impl<'a> Uploads<'a> {
    /// Frees effect images this frame has not used, for a scene without effects.
    #[inline]
    pub fn release_effects(&mut self) {
        self.0.release_effects()
    }

    /// The last pass that reads `layer` is recorded: later layers can use its image.
    #[inline]
    pub fn recycle_layer(&mut self, layer: LayerImage) {
        self.0.recycle_layer(layer)
    }

    /// Keeps `layer` for later frames as `id`, once this one is submitted. An idle canvas
    /// frees it all the same: ask [`super::Canvas::keeps_layer`] first.
    #[inline]
    pub fn keep_layer(&mut self, id: u32, layer: &LayerImage) {
        self.0.keep_layer(id, layer)
    }

    /// The layer of `area` kept as `id`.
    #[inline]
    pub fn kept_layer(&mut self, id: u32, area: Area) -> Option<LayerImage> {
        self.0.kept_layer(id, area)
    }

    /// Keeps the cells of `blurred` like [`Self::keep_layer`].
    #[inline]
    pub fn keep_blur(&mut self, id: u32, blurred: &Blurred) {
        self.0.keep_blur(id, blurred)
    }

    /// The blur of `area` with `spec` kept as `id`.
    #[inline]
    pub fn kept_blur(&mut self, id: u32, area: Area, spec: BlurSpec) -> Option<Blurred> {
        self.0.kept_blur(id, area, spec)
    }

    /// Lets go of every kept image whose id `keep` rejects.
    #[inline]
    pub fn release_kept(&mut self, keep: impl Fn(u32) -> bool) {
        self.0.release_kept(keep)
    }

    /// Begins an offscreen layer covering output `area`. Its contents are
    /// undefined until drawn.
    #[inline]
    pub fn layer(&mut self, area: Area) -> Result<Layer<'_>> {
        self.0.layer(area).map(Layer)
    }

    /// Blurs `layer` on the output-aligned grid of `spec` for output
    /// `target`. The layer must cover `target` plus the grid halo, clipped
    /// to the bounds that samples clamp into.
    #[inline]
    pub fn blur(&mut self, layer: &LayerImage, target: Area, spec: BlurSpec) -> Result<Blurred> {
        self.0.blur(layer, target, spec)
    }

    /// Makes blur cache `id` hold the cells that reconstructing output
    /// `area` reads. Returns true when they are new: every cell must then be
    /// written with `blur_into` before `cached` is drawn.
    #[inline]
    pub fn blur_cache(&mut self, id: u32, area: Area, spec: BlurSpec) -> Result<bool> {
        self.0.blur_cache(id, area, spec)
    }

    /// The cells of cache `id`, drawn with the frost of `spec`.
    #[inline]
    pub fn cached(&self, id: u32, spec: BlurSpec) -> Option<Blurred> {
        self.0.cached(id, spec)
    }

    /// Frees blur caches whose id `keep` rejects, once this frame completes.
    #[inline]
    pub fn retain_blur_caches(&mut self, keep: impl Fn(u32) -> bool) {
        self.0.retain_blur_caches(keep)
    }

    /// Blurs `layer` into the cells of cache `id` that reconstructing output
    /// `target` reads; the layer covers `target` as for `blur`.
    #[inline]
    pub fn blur_into(
        &mut self,
        id: u32,
        layer: LayerImage,
        target: Area,
        spec: BlurSpec,
    ) -> Result<()> {
        self.0.blur_into(id, layer, target, spec)
    }

    /// Like `blur_into` for a layer consisting solely of a fully opaque
    /// blit of `texture` to `image`, clipped to `source`. Returns false
    /// without writing if the normal layer path is required.
    #[inline]
    pub fn blur_opaque_into(
        &mut self,
        id: u32,
        texture_image: (u32, Area),
        source: Area,
        target: Area,
        spec: BlurSpec,
    ) -> Result<bool> {
        self.0
            .blur_opaque_into(id, texture_image, source, target, spec)
    }

    /// The capture readback of this frame shows `layer` over its area instead
    /// of the frame. The area must lie inside the readback area.
    #[inline]
    pub fn patch_capture(&mut self, layer: LayerImage) -> Result<()> {
        self.0.patch_capture(layer)
    }

    /// See [`Canvas::commit_stats_take`].
    #[inline]
    pub fn commit_stats_take(&mut self, id: u32) -> CommitStats {
        self.0.commit_stats_take(id)
    }

    /// Records the copies of commits waiting for texture `id`. Returns whether any.
    #[inline]
    pub fn apply_commits(&mut self, id: u32) -> Result<bool> {
        self.0.apply_commits(id)
    }

    /// Draws surface `id` from `texture` this frame instead of an uploaded
    /// texture. The submission waits on the client's pending writes on the GPU,
    /// and the frame becomes the dma-buf's implicit read fence.
    #[inline]
    pub fn dmabuf(&mut self, id: u32, texture: &DmabufTexture, draw: DmabufDraw<'_>) -> Result<()> {
        self.0.dmabuf(id, texture, draw)
    }

    /// See [`Canvas::downscale_source`].
    #[inline]
    pub fn downscale_source(&self, id: u32, spec: &Downscale) -> DownscaleSource {
        self.0.downscale_source(id, spec)
    }

    /// Runs `upload` against a source texture standing in for `id` at buffer
    /// size, then resamples what it wrote into `id`'s physical target. A
    /// buffer-size texture already at `id` serves as the source and is retired.
    #[inline]
    pub fn downscale(
        &mut self,
        id: u32,
        spec: Downscale,
        upload: impl FnOnce(&mut Self) -> Result<()>,
    ) -> Result<()> {
        self.0
            .downscale(id, spec, |uploads| upload(Uploads::wrap_mut(uploads)))
    }

    /// Configures whether subsequent `Uploads::layer` allocations during this frame use
    /// `Kind::HdrLayer` (`A2B10G10R10_UNORM` Gamma 2.2 `H`) instead of BGRA8.
    #[inline]
    pub fn set_hdr_scene(&mut self, params: Option<HdrSceneParams>) -> Result<()> {
        self.0.set_hdr_scene(params)
    }

    /// Begins an offscreen 10-bpc Gamma 2.2 HDR backdrop layer covering output `area`.
    #[inline]
    pub fn hdr_layer(&mut self, area: Area, params: HdrSceneParams) -> Result<Layer<'_>> {
        self.0.hdr_layer(area, params).map(Layer)
    }

    /// Ends the upload phase and begins the unified 10-bpc Gamma 2.2 HDR scene pass.
    #[inline]
    pub fn hdr_scene(self, params: HdrSceneParams) -> Result<Paint<'a>> {
        self.0.hdr_scene(params).map(Paint)
    }

    /// Copies `rect` of texture `id` on the GPU straight from `pin`, whose rows
    /// start `offset` bytes in and lie `stride` bytes apart. Returns false, recording
    /// nothing, when the device cannot import the pages or the texture is not 32-bit.
    #[inline]
    pub fn write_pinned(
        &mut self,
        id: u32,
        rect: Area,
        pin: &PixelPin,
        offset: usize,
        stride: usize,
    ) -> Result<bool> {
        self.0.write_pinned(id, rect, pin, offset, stride)
    }

    /// Copies `regions` of this frame's displayed image (BGRA, or PQ codes when
    /// `codes`) into the mirror. The first frame after the mirror was made, or after
    /// its kind changed, copies the whole frame, so the mirror always holds the frame
    /// on screen. Returns the regions copied.
    #[inline]
    pub fn mirror_output(
        &mut self,
        codes: bool,
        regions: impl Iterator<Item = Area>,
    ) -> Result<&[Area]> {
        self.0.mirror_output(codes, regions)
    }

    /// Pointer sprites the SDR display pass blits over the finished frame, after
    /// captures copied it: texture id, sprite viewport, visible clip.
    #[inline]
    pub fn display_sprites(&mut self, sprites: impl Iterator<Item = (u32, Area, Area)>) {
        self.0.display_sprites(sprites)
    }

    /// Renders `source`, a dma-buf this frame samples or an uploaded texture, as
    /// premultiplied A2R10G10B10 PQ codes (SHADOW with a PQ `transform`) of
    /// `width` × `height` texels, and copies them for `Canvas::take_pq` under
    /// `id` once this frame completes.
    #[inline]
    pub fn read_pq(
        &mut self,
        source_id: (u32, u32),
        width_height: (u32, u32),
        transform: &shaders::Color,
    ) -> Result<()> {
        self.0.read_pq(source_id, width_height, transform)
    }

    /// Delay this private test frame with a host-signaled Vulkan semaphore.
    /// ```
    /// # fn probe(uploads: &mut stilra_sys_vulkan_canvas::Uploads<'_>) -> std::io::Result<()> {
    /// uploads.probe_dependency_wait()?;
    /// # Ok(()) }
    /// ```
    #[inline]
    pub fn probe_dependency_wait(&mut self) -> Result<()> {
        self.0.probe_dependency_wait()
    }

    /// Whether a submitted frame initialized the scene mapping. Its first use covers
    /// the entire output, even if sparse damage happens to span both corners.
    #[inline]
    pub fn has_capture_storage(&self) -> bool {
        self.0.has_capture_storage()
    }

    /// Scene transfer regions selected by capture_output, before any later
    /// exclusion patch changes the packing to one bounding rectangle.
    #[inline]
    pub fn capture_copy_count(&self) -> usize {
        self.0.capture_copy_count()
    }

    /// Download the changed scene region into packed rows in a persistent mapping.
    /// `damage` bounds all `regions`. The first download initializes the full
    /// image. Returns the bounds to use for exclusion patches.
    #[inline]
    pub fn capture_output(
        &mut self,
        planes: CapturePlanes,
        damage: Option<Area>,
        regions: impl Iterator<Item = Area>,
    ) -> Result<Option<Area>> {
        self.0.capture_output(planes, damage, regions)
    }

    /// Paints the original scene and submits the tuned output, `shade` blended over
    /// it (display-only). The LUT texture holds 256 RGB entries encoding the output
    /// profile's channel response.
    #[inline]
    pub fn tuned_output(
        self,
        lut_transform: (u32, &Color),
        damage: impl IntoIterator<Item = Area>,
        draw: impl FnOnce(&mut Paint<'_>) -> Result<()>,
        shade: &[(Area, [f32; 4])],
        overlay: impl Iterator<Item = (Area, [f32; 4])>,
    ) -> Result<OwnedFd> {
        self.0.tuned_output(
            lut_transform,
            damage,
            |paint| draw(Paint::wrap_mut(paint)),
            shade,
            overlay,
        )
    }

    /// End the current measured GPU interval at this position in the command stream.
    #[inline]
    pub fn gpu_boundary(&mut self, stage: &'static str) {
        self.0.gpu_boundary(stage)
    }

    /// End an upload interval attributable to a surface.
    #[inline]
    pub fn gpu_upload_boundary(&mut self, surface: u32) {
        self.0.gpu_upload_boundary(surface)
    }

    /// Orders a copy after an earlier transfer that may update the same texels.
    #[inline]
    pub fn order_upload_writes(&self) {
        self.0.order_upload_writes()
    }

    /// Uploads a cube for an output calibration pass if its profile changed.
    #[inline]
    pub fn color_cube(
        &mut self,
        id: u32,
        side: u32,
        texels: &[[f32; 4]],
        changed: bool,
    ) -> Result<()> {
        self.0.color_cube(id, side, texels, changed)
    }

    /// Drops resources rejected by `keep`, retiring those the current recording uses.
    #[inline]
    pub fn retain(&mut self, keep: impl Fn(u32) -> bool) {
        self.0.retain(keep)
    }

    /// Returns true if the caller must upload the entire surface.
    #[inline]
    pub fn texture(&mut self, id: u32, width: u32, height: u32, alpha: bool) -> Result<bool> {
        self.0.texture(id, width, height, alpha)
    }

    /// Like `texture`, with texels of `format`.
    #[inline]
    pub fn texture_as(
        &mut self,
        id: u32,
        width: u32,
        height: u32,
        alpha: bool,
        format: Format,
    ) -> Result<bool> {
        self.0.texture_as(id, width, height, alpha, format)
    }

    /// Like `texture`, but interpolates adjacent texels when drawn at another size.
    #[inline]
    pub fn linear_texture(
        &mut self,
        id: u32,
        width: u32,
        height: u32,
        alpha: bool,
    ) -> Result<bool> {
        self.0.linear_texture(id, width, height, alpha)
    }

    /// Records a copy of `rect` from `pixels`, a full texture image with tightly packed
    /// rows. Rows with a `solid_rows` color are filled with it instead of copied.
    #[inline]
    pub fn write(
        &mut self,
        id: u32,
        rect: Area,
        pixels: &[u8],
        solid_rows: &[Option<[u8; 4]>],
    ) -> Result<()> {
        self.0.write(id, rect, pixels, solid_rows)
    }

    /// Like `write`, with `pixels` rows `stride` bytes apart, such as a client
    /// buffer mapping; `None` means tightly packed. The last row may end at its
    /// last pixel.
    #[inline]
    pub fn write_strided(
        &mut self,
        id: u32,
        rect: Area,
        pixels: &[u8],
        stride: Option<usize>,
        solid_rows: &[Option<[u8; 4]>],
    ) -> Result<()> {
        self.0.write_strided(id, rect, pixels, stride, solid_rows)
    }

    /// Read-only access to the owning canvas (e.g., to re-import an evicted DMA-BUF).
    #[inline]
    pub fn canvas(&self) -> &Canvas {
        Canvas::wrap_ref(self.0.canvas())
    }

    /// Ends the upload phase and begins the draw pass.
    #[inline]
    pub fn paint(self) -> Result<Paint<'a>> {
        self.0.paint().map(Paint)
    }

    /// Staged bytes, frame-staging pool hit/miss and pinned bytes of this frame's
    /// composition-time writes to texture `id`, since the last call.
    #[inline]
    pub fn write_stats_take(&mut self, id: u32) -> super::CommitStats {
        self.0.write_stats_take(id)
    }
}
