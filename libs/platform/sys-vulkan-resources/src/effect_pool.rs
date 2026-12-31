//! Per-canvas pool of effect images and the blur caches kept across frames.
use super::QuadPipelines;
use super::blur_kernel::{GridKernel, Kernels};
use super::layers::{EffectImage, Kind, Shown};
use std::collections::HashMap;
use std::io::Result;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Image edges round up to this many pixels, so nearby sizes share images.
const SIZE_STEP: u32 = 64;

/// Across frames, reuse images up to four times the rounded request's area.
/// Nearby sizes still share storage without small effects keeping large images alive.
const REUSE_AREA: u64 = 4;

/// Cache edges round up to this many cells: a window moved over the blur grid needs one
/// cell more or less along an edge from frame to frame.
const CACHE_STEP: u32 = 16;

/// Frames an unused image survives before it is freed.
const IDLE_FRAMES: u64 = 32;

/// The next generation: unique in the process, so a token never matches another canvas.
fn next_generation() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);

    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// A float image kept across frames, holding blurred grid cells.
pub struct CacheImage {
    pub image: EffectImage,
    /// Grid cell of texel (0, 0) and cells in use. The image may be larger.
    pub cells: [i32; 2],
    pub size: [i32; 2],
    /// Whether a pass wrote it, so later passes preserve its texels.
    pub written: bool,
    /// Allocated only while a new cache is being populated in tiles.
    pub coverage: Vec<bool>,
    pub kernel: Option<GridKernel>,
    pub pending: bool,
}

/// Effect images of one canvas, reused across frames.
#[derive(Default)]
pub struct EffectImages {
    /// Gaussian coefficients shared by this canvas's filter and reconstruction passes.
    pub kernels: Kernels,
    images: Vec<Option<EffectImage>>,
    frame: u64,
    /// Blurred grid caches by caller id, kept until the caller drops them.
    caches: HashMap<u32, CacheImage>,
    /// Dropped caches, kept until the frame that may have read them completes.
    retired: Vec<CacheImage>,
}

impl EffectImages {
    /// Starts a frame: every image is free again, and images idle for
    /// `IDLE_FRAMES` frames are freed. The previous frame has completed.
    pub fn rewind(&mut self) {
        for cache in self.caches.values_mut() {
            if std::mem::take(&mut cache.pending) {
                cache.written = false;
            }
        }
        self.frame += 1;
        let frame = self.frame;
        self.images.retain(|slot| {
            slot.as_ref()
                .is_some_and(|image| image.used + IDLE_FRAMES > frame)
        });
        self.reap_completed();
    }

    #[inline]
    pub fn submitted(&mut self) {
        for cache in self.caches.values_mut() {
            cache.pending = false;
        }
    }

    /// Releases retired blur caches after the last submission completes.
    #[inline]
    pub fn reap_completed(&mut self) {
        self.retired.clear();
    }

    /// Frees every image no request of this frame uses. The previous frame
    /// has completed.
    pub fn release_idle(&mut self) {
        let frame = self.frame;
        // Preserve live indices until rewind, even when predecessors go idle.
        for slot in &mut self.images {
            if slot.as_ref().is_some_and(|image| image.used != frame) {
                *slot = None;
            }
        }

        while self.images.last().is_some_and(Option::is_none) {
            self.images.pop();
        }
    }

    /// Whether any pooled scratch effect images are currently retained.
    #[inline]
    pub fn has_pooled(&self) -> bool {
        !self.images.is_empty()
    }

    /// Frees every pooled scratch effect image once the last submission has
    /// completed and the compositor is idle at 0 FPS. Cross-frame blur caches
    /// stay intact.
    // PERF: P-effect-idle — release pooled Vulkan effect images at 0 FPS idle
    // instead of waiting for 32 future frames; see effect_pool_tests & staging tests.
    #[inline]
    pub fn release_all_pooled(&mut self) {
        self.images.clear();
        self.reap_completed();
    }

    /// Returns the index of an image of `kind` at least `width` x `height`
    /// whose contents are no longer needed, creating one if needed.
    pub fn acquire(
        &mut self,
        graphics: &Rc<QuadPipelines>,
        kind: Kind,
        width: u32,
        height: u32,
    ) -> Result<usize> {
        let frame = self.frame;
        let round = |edge: u32| edge.div_ceil(SIZE_STEP) * SIZE_STEP;
        let (width, height) = (round(width), round(height));
        let area_limit = (u64::from(width) * u64::from(height)).saturating_mul(REUSE_AREA);
        let free = self
            .images
            .iter()
            .enumerate()
            .filter_map(|(i, slot)| Some((i, slot.as_ref()?)))
            .filter(|(_, image)| {
                (image.used != frame || image.reusable)
                    && image.held.is_none()
                    && image.kind == kind
                    && image.width >= width
                    && image.height >= height
                    // Same-frame recycling cannot extend the image's retention.
                    && (image.used == frame
                        || u64::from(image.width) * u64::from(image.height) <= area_limit)
            })
            .min_by_key(|(_, image)| image.storage.allocation_bytes())
            .map(|(index, _)| index);

        let index = match free {
            Some(index) => index,
            None => {
                let image = EffectImage::new(graphics.clone(), kind, width, height)?;
                self.images.push(Some(image));
                self.images.len() - 1
            }
        };

        let image = self.images[index].as_mut().expect("live image");
        image.used = frame;
        image.generation = next_generation();
        self.images[index].as_mut().expect("live image").reusable = false;

        Ok(index)
    }

    /// The last reader was recorded. The next discard barrier orders its reads
    /// before the overwrite. Keep `used` current so idle cleanup cannot destroy
    /// storage referenced by the command buffer.
    #[inline]
    pub fn recycle(&mut self, index: usize) {
        self.images[index].as_mut().expect("live image").reusable = true;
    }

    /// Image `index`, if a token of `generation` still names it: no later owner took
    /// it, this frame made it and it is at least `width` x `height`.
    #[inline]
    pub fn current(
        &self,
        index: usize,
        generation: u64,
        width: u32,
        height: u32,
    ) -> Option<&EffectImage> {
        let image = self.images.get(index).and_then(Option::as_ref)?;
        let fits = image.width >= width && image.height >= height;

        (image.generation == generation && image.used == self.frame && fits).then_some(image)
    }

    /// Keeps the contents of an image for later frames as `id`. It is still freed with the
    /// other pooled images, when idle or out of use.
    #[inline]
    pub fn hold(&mut self, id: u32, index: usize, shown: Shown) {
        self.release_held(|held| held != id);
        self.images[index].as_mut().expect("live image").held = Some((id, shown));
    }

    /// Whether the next frame can still use the image held as `id`.
    #[inline]
    pub fn holds(&self, id: u32) -> bool {
        let kept = |image: &EffectImage| image.used + IDLE_FRAMES > self.frame + 1;
        let named = |image: &EffectImage| image.held.is_some_and(|(held, _)| held == id);

        self.images
            .iter()
            .flatten()
            .any(|image| named(image) && kept(image))
    }

    /// The image held as `id` showing `shown`, for this frame.
    pub fn held(&mut self, id: u32, shown: Shown) -> Option<usize> {
        let index = self.images.iter().position(|slot| {
            let held = slot.as_ref().and_then(|image| image.held);

            held.is_some_and(|held| held.0 == id && held.1 == shown)
        })?;
        let image = self.images[index].as_mut().expect("live image");

        // Tokens of earlier frames stay stale; those of this frame stay valid.
        if image.used != self.frame {
            image.used = self.frame;
            image.generation = next_generation();
        }

        Some(index)
    }

    /// Images held under an id `keep` rejects can serve any request again.
    #[inline]
    pub fn release_held(&mut self, keep: impl Fn(u32) -> bool) {
        for image in self.images.iter_mut().flatten() {
            image.held = image.held.filter(|(id, _)| keep(*id));
        }
    }

    #[inline]
    pub fn get(&self, index: usize) -> &EffectImage {
        self.images[index].as_ref().expect("live image")
    }

    /// Bytes held by effect images and caches.
    #[inline]
    pub fn bytes(&self) -> usize {
        let pool: usize = self.images.iter().flatten().map(EffectImage::bytes).sum();
        let caches: usize = self.caches.values().map(|cache| cache.image.bytes()).sum();

        pool + caches
    }

    /// Device allocations of pooled images, live caches and deferred cache releases.
    /// Separate from the legacy extent-size total above, which excludes retired caches.
    pub fn allocations(&self) -> [usize; 3] {
        [
            self.images
                .iter()
                .flatten()
                .map(|image| image.storage.allocation_bytes())
                .sum(),
            self.caches
                .values()
                .map(|cache| cache.image.storage.allocation_bytes())
                .sum(),
            self.retired
                .iter()
                .map(|cache| cache.image.storage.allocation_bytes())
                .sum(),
        ]
    }

    pub fn cache_memory(&self) -> impl Iterator<Item = (u32, (u32, u32), usize)> + '_ {
        self.caches.iter().map(|(&id, cache)| {
            let image = &cache.image;
            (
                id,
                (image.width, image.height),
                image.storage.allocation_bytes(),
            )
        })
    }

    /// Makes cache `id` hold `size` cells from `cells`. Returns true when its texels are
    /// new and must all be written. An image that still fits, with at most one step to
    /// spare, is kept: the first write discards its texels after every submitted read.
    pub fn cache(
        &mut self,
        graphics: &Rc<QuadPipelines>,
        id: u32,
        cells: [i32; 2],
        size: [i32; 2],
    ) -> Result<bool> {
        if let Some(cache) = self.caches.get(&id)
            && cache.cells == cells
            && cache.size == size
        {
            return Ok(false);
        }

        let [width, height] = size.map(|edge| (edge as u32).next_multiple_of(CACHE_STEP));

        if let Some(cache) = self.caches.get_mut(&id)
            && [(cache.image.width, width), (cache.image.height, height)]
                .iter()
                .all(|&(have, need)| (need..=need + CACHE_STEP).contains(&have))
        {
            cache.cells = cells;
            cache.size = size;
            cache.written = false;
            return Ok(true);
        }

        let image = EffectImage::new(graphics.clone(), Kind::Float, width, height)?;
        let cache = CacheImage {
            image,
            cells,
            size,
            written: false,
            coverage: Vec::new(),
            kernel: None,
            pending: false,
        };

        self.retired.extend(self.caches.insert(id, cache));

        Ok(true)
    }

    #[inline]
    pub fn cached(&self, id: u32) -> Option<&CacheImage> {
        self.caches.get(&id)
    }

    #[inline]
    pub fn cached_mut(&mut self, id: u32) -> Option<&mut CacheImage> {
        self.caches.get_mut(&id)
    }

    /// Frees caches whose id `keep` rejects once this frame completes.
    #[inline]
    pub fn retain_caches(&mut self, keep: impl Fn(u32) -> bool) {
        let dropped = self.caches.extract_if(|id, _| !keep(*id));
        self.retired.extend(dropped.map(|(_, cache)| cache));
    }
}

#[cfg(test)]
mod tests;
