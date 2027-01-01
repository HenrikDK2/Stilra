//! The public canvas: one output's attachment, command slot and surface textures.

mod output;

use super::*;
use external::{ImageSize, Plane};
use stilra_sys_vulkan_commit::prelude::*;
use stilra_sys_vulkan_effects::prelude::*;
use stilra_sys_vulkan_hdr::prelude::*;

/// One output's attachment, command slot and surface textures.
///
/// Fields drop in order: drain the command slot before freeing referenced resources.
#[repr(transparent)]
pub struct Canvas(pub(super) inner::Canvas);

impl Canvas {
    pub(super) fn wrap_ref(canvas: &inner::Canvas) -> &Self {
        // SAFETY: `Self` is a transparent wrapper of `inner::Canvas`, and the
        // returned reference keeps the lifetime of the argument.
        unsafe { &*std::ptr::from_ref(canvas).cast::<Self>() }
    }
}

impl Canvas {
    /// Bytes held by effect images and blur caches.
    #[inline]
    pub fn effect_bytes(&self) -> usize {
        self.0.effect_bytes()
    }

    /// Whether the next frame can use the layer kept as `id`.
    #[inline]
    pub fn keeps_layer(&self, id: u32) -> bool {
        self.0.keeps_layer(id)
    }

    /// The device this canvas renders on, for sharing with other users of the GPU.
    #[inline]
    pub fn device(&self) -> &Rc<super::Device> {
        self.0.device()
    }

    /// Whether `sim_counters` instrumentation is active on this canvas.
    #[inline]
    pub fn sim_counters_active(&self) -> bool {
        self.0.sim_counters_active()
    }

    #[inline]
    pub fn new(graphics: Rc<QuadPipelines>, width: u32, height: u32) -> Result<Self> {
        // SAFETY: the inner canvas is a private field, so safe code never reaches it.
        unsafe { inner::Canvas::new(graphics, width, height) }.map(Self)
    }

    /// Counts cached textures and retired textures held for the in-flight frame.
    #[inline]
    pub fn texture_counts(&self) -> (usize, usize) {
        self.0.texture_counts()
    }

    /// Confirms the last submitted frame finished on the device. Call after its
    /// sync_file signals: a lost device or failed submission reports
    /// `BrokenPipe` for `VK_ERROR_DEVICE_LOST`, which a signalled fence alone hides.
    #[inline]
    pub fn completed(&self) -> Result<()> {
        self.0.completed()
    }

    /// Whether no submitted frame is still running.
    #[inline]
    pub fn idle(&self) -> Result<bool> {
        self.0.idle()
    }

    /// Counts the frames begun on this canvas.
    #[inline]
    pub fn frame(&self) -> u64 {
        self.0.frame()
    }

    /// Release resources removed by the last frame once the submission has finished.
    #[inline]
    pub fn reap_completed(&mut self) -> Result<()> {
        self.0.reap_completed()
    }

    #[inline]
    pub fn begin(&mut self) -> Result<Paint<'_>> {
        self.0.begin().map(Paint)
    }

    #[inline]
    pub fn uploads(&mut self) -> Result<Uploads<'_>> {
        self.0.uploads().map(Uploads)
    }

    /// Shows `area` of the desktop from now on. Another size replaces the images, scanout
    /// ones too: returns true, and the next frame repaints all of them. Call after the last
    /// submission signals its completion fd to avoid waiting on the rendering thread.
    /// Imported textures and upload storage remain valid.
    #[inline]
    pub fn show(&mut self, area: Area) -> Result<bool> {
        self.0.show(area)
    }

    /// Whether `id` currently holds an ordinary uploaded or render-target texture.
    #[inline]
    pub fn has_texture(&self, id: u32) -> bool {
        self.0.has_texture(id)
    }

    /// Whether `id` was recently bound for direct dma-buf sampling via `Uploads::dmabuf`.
    #[inline]
    pub fn dmabuf_sampled(&self, id: u32) -> bool {
        self.0.dmabuf_sampled(id)
    }

    /// Keeps the image of texture `from` as `to`, replacing what `to` held. Returns
    /// false, changing nothing, when `from` has no finished image: none at all, one whose
    /// frame was never submitted, or one that commits still wait for.
    #[inline]
    pub fn move_texture(&mut self, from: u32, to: u32) -> bool {
        self.0.move_texture(from, to)
    }

    /// Removes an obsolete surface image and its pending uploads. Resources used by
    /// the current recording stay retired until its submitted work completes or the
    /// unsubmitted recording is reset. A confirmed submission needs no further frame.
    #[inline]
    pub fn discard_texture(&mut self, id: u32) {
        self.0.discard_texture(id)
    }

    /// Create and discard independent graphics pipelines for a cold setup measurement.
    #[inline]
    pub fn measure_pipeline_setup(&self) -> std::io::Result<()> {
        self.0.measure_pipeline_setup()
    }

    /// Whether `id` has a surface texture of this size and filter, ready for commit
    /// copies. `linear` textures are buffer-size images sampled at another size.
    #[inline]
    pub fn texture_matches(
        &self,
        id: u32,
        width: u32,
        height: u32,
        alpha: bool,
        linear: bool,
    ) -> bool {
        self.0.texture_matches(id, width, height, alpha, linear)
    }

    /// Whether commits of texture `id` wait for the next frame's upload.
    #[inline]
    pub fn commit_pending(&self, id: u32) -> bool {
        self.0.commit_pending(id)
    }

    /// Commits of texture `id` waiting for the next frame, and the area they cover.
    /// Callers merge many into one before reserving more (SYS-03).
    #[inline]
    pub fn commit_extent(&self, id: u32) -> (usize, Option<Area>) {
        self.0.commit_extent(id)
    }

    /// Reserves packed BGRA rows for `rect` of texture `id`; the next frame uploads
    /// them in order. Earlier copies that `rect` overwrites are dropped.
    #[inline]
    pub fn commit_reserve(&mut self, id: u32, rect: Area) -> Result<&mut [u8]> {
        self.0.commit_reserve(id, rect)
    }

    /// Bytes, rect count and staging pool hit/miss of the commits reserved for texture `id`
    /// since the last call.
    #[inline]
    pub fn commit_stats_take(&mut self, id: u32) -> CommitStats {
        self.0.commit_stats_take(id)
    }

    /// Forgets commits that texture `id` will never upload; their buffers stay
    /// pooled for its next commits.
    #[inline]
    pub fn commit_discard(&mut self, id: u32) {
        self.0.commit_discard(id)
    }

    /// Also frees the staging buffer texture `id` keeps for its next commits.
    #[inline]
    pub fn commit_release(&mut self, id: u32) {
        self.0.commit_release(id)
    }

    /// Rebuilds packed BGRA pixels in fresh storage, including unsubmitted commits.
    /// Only private, unpublished pages can be a GPU destination. A failed transfer
    /// must never leave a caller holding memory that the device may still write.
    #[inline]
    pub fn read_texture_pixels(&mut self, id: u32, size: usize) -> Result<PixelMemory> {
        self.0.read_texture_pixels(id, size)
    }

    /// The same owned download, with host intervals for completed stages.
    #[inline]
    pub fn timed_texture_pixels(
        &mut self,
        id: u32,
        size: usize,
    ) -> (Result<PixelMemory>, TextureReadTiming) {
        self.0.timed_texture_pixels(id, size)
    }

    /// Reads texture `id` as packed BGRA rows into `out`, then overlays the commits
    /// no frame has uploaded yet. Waits for the frame in flight.
    #[inline]
    pub fn read_texture(&mut self, id: u32, out: &mut [u8]) -> Result<()> {
        self.0.read_texture(id, out)
    }

    /// Takes a staging buffer of at least `len` bytes for texture `id`'s next commit,
    /// filled off this thread and handed back with `commit_attach` or
    /// `commit_return`. A new buffer is zeroed by its target, not here.
    #[inline]
    pub fn commit_detach(&mut self, id: u32, len: usize) -> std::io::Result<DetachedRows> {
        self.0.commit_detach(id, len)
    }

    /// Whether `rows` came from this canvas's device and no target writes it.
    #[inline]
    pub fn commit_owns(&self, rows: &mut DetachedRows) -> bool {
        self.0.commit_owns(rows)
    }

    /// Queues the filled `rows` as the copy of `rect` into texture `id`, like
    /// `commit_reserve` followed by the copy. Hands `rows` back unless
    /// `commit_owns` holds, `id` exists, `rect` fits inside `id`, and `rows` is
    /// exactly `rect`'s size.
    #[inline]
    pub fn commit_attach(
        &mut self,
        id: u32,
        rect: Area,
        rows: DetachedRows,
    ) -> std::result::Result<(), DetachedRows> {
        self.0.commit_attach(id, rect, rows)
    }

    /// Takes back `rows` whose copy will not be uploaded; it stays pooled for
    /// texture `id` when it is this device's and initialized.
    #[inline]
    pub fn commit_return(&mut self, id: u32, rows: DetachedRows) {
        self.0.commit_return(id, rows)
    }

    /// Output size in pixels.
    #[inline]
    pub fn size(&self) -> (u32, u32) {
        self.0.size()
    }

    /// Imports the modifier `planes` of one dma-buf for sampling in place.
    /// Y'CbCr formats need `ycbcr`, the conversion to R'G'B'; packed RGB
    /// ignores it. Fails when the device cannot sample this format, modifier,
    /// plane count, conversion or size from a dma-buf; callers then copy the
    /// pixels instead.
    #[inline]
    pub fn import_dmabuf(
        &self,
        size: ImageSize,
        format: Format,
        modifier: u64,
        planes: &[Plane<'_>],
        ycbcr: Option<Ycbcr>,
    ) -> Result<DmabufTexture> {
        self.0.import_dmabuf(size, format, modifier, planes, ycbcr)
    }

    /// Imports a 4:2:0 image with chroma on the second luma row of each pair.
    #[inline]
    pub fn import_bottom_sited(
        &self,
        size: ImageSize,
        format: Format,
        modifier: u64,
        planes: &[Plane<'_>],
        conversion: Ycbcr,
    ) -> Result<DmabufTexture> {
        self.0
            .import_bottom_sited(size, format, modifier, planes, conversion)
    }

    /// Source size of the submitted downscale target at the given physical size.
    #[inline]
    pub fn downscale_buffer(&self, id: u32, width_height: (u32, u32)) -> Option<(u32, u32)> {
        self.0.downscale_buffer(id, width_height)
    }

    /// Whether `id` holds a submitted downscale target of the requested physical size.
    #[inline]
    pub fn downscale_target_matches(&self, id: u32, size: (u32, u32)) -> bool {
        self.0.downscale_target_matches(id, size)
    }

    /// Which texture a downscale of `id` per `spec` would start from.
    #[inline]
    pub fn downscale_source(&self, id: u32, spec: &Downscale) -> DownscaleSource {
        self.0.downscale_source(id, spec)
    }

    /// Create an independent offscreen attachment on the canvas device.
    #[inline]
    pub fn offscreen_target(&self, width: u32, height: u32) -> std::io::Result<OutputTarget> {
        self.0.offscreen_target(width, height)
    }

    /// Sample retained renderer storage without allocating or waiting for the queue.
    #[inline]
    pub fn memory(&self) -> CanvasMemory {
        self.0.memory()
    }

    /// Live blur-cache owner IDs, dimensions and device allocations. These overlap
    /// the cached effect aggregate; IDs are renderer cache IDs, not surface IDs.
    #[inline]
    pub fn effect_cache_memory(&self) -> impl Iterator<Item = (u32, (u32, u32), usize)> + '_ {
        self.0.effect_cache_memory()
    }

    /// List cached textures and their device allocation sizes.
    #[inline]
    pub fn texture_memory(&self) -> impl Iterator<Item = TextureMemory> + '_ {
        self.0.texture_memory()
    }

    /// Query the driver's current usage and budget estimates for supported heaps.
    #[inline]
    pub fn heap_memory(&self) -> impl Iterator<Item = HeapMemory> {
        self.0.heap_memory()
    }

    /// The mirror: the displayed frame, rows of `width` words (BGRA8, or XRGB2101010
    /// codes on HDR). Read only after the fence of the frame that copied into it.
    #[inline]
    pub fn mirror(&self) -> Result<Option<&[u8]>> {
        self.0.mirror()
    }

    /// Drops the mirror; the next `mirror_output` copies a whole frame again.
    #[inline]
    pub fn drop_mirror(&mut self) {
        self.0.drop_mirror()
    }

    /// Packed A2R10G10B10 PQ rows that `Uploads::read_pq` copied for `id`, once
    /// their frame completed; each copy is taken once. Call after the frame's
    /// fence signals.
    #[inline]
    pub fn take_pq(&mut self, id: u32) -> Result<Option<&[u8]>> {
        self.0.take_pq(id)
    }

    /// When the last client write fence this frame waited on signalled; `None`
    /// when none was pending or one is unreadable. Not profiler-gated: pacing.
    /// ```
    /// # fn pace(canvas: &stilra_sys_vulkan_canvas::Canvas) {
    /// println!("{:?}", canvas.client_wait_ns());
    /// # }
    /// ```
    #[inline]
    pub fn client_wait_ns(&self) -> Option<u64> {
        self.0.client_wait_ns()
    }

    /// Drain the observed dependencies of the last submitted frame.
    /// ```
    /// # fn report(canvas: &mut stilra_sys_vulkan_canvas::Canvas) {
    /// canvas.gpu_dependencies(|surface, _, _, signal| println!("{surface}: {signal:?}"));
    /// # }
    /// ```
    #[inline]
    pub fn gpu_dependencies(&mut self, report: impl FnMut(u32, u32, u64, Option<u64>)) {
        self.0.gpu_dependencies(report)
    }

    /// Completed scene regions and packed BGRA rows. Call after the capture fence signals.
    #[inline]
    pub fn captured_output(&self) -> Result<impl Iterator<Item = (Area, &[u8])>> {
        self.0.captured_output()
    }

    /// Completed PQ area and packed codes from the same submission as the BGRA scene.
    #[inline]
    pub fn captured_codes(&self) -> Result<Option<(Area, &[u8])>> {
        self.0.captured_codes()
    }

    /// Synchronous explicit dump. Normal presentation never maps the attachment.
    #[inline]
    pub fn dump(&mut self) -> Result<Vec<u8>> {
        self.0.dump()
    }

    /// Synchronous dump of the PQ code image as native XRGB2101010 words;
    /// `None` until an HDR frame was submitted.
    #[inline]
    pub fn dump_codes(&mut self) -> Result<Option<Vec<u8>>> {
        self.0.dump_codes()
    }

    /// Test hook: synchronous dump of PQ swapchain image `index` itself (not the shared
    /// code image `dump_codes` prefers); `None` without a PQ swapchain or index.
    #[inline]
    pub fn dump_chain_codes(&mut self, index: usize) -> Result<Option<Vec<u8>>> {
        self.0.dump_chain_codes(index)
    }
}
