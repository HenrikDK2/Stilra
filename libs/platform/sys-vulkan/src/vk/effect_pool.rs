//! Per-canvas pool of effect images and the blur caches kept across frames.
use super::QuadPipelines;
use super::blur_kernel::Kernels;
use super::layers::{EffectImage, Kind};
use std::collections::HashMap;
use std::io::Result;
use std::rc::Rc;

/// Image edges round up to this many pixels, so nearby sizes share images.
const SIZE_STEP: u32 = 64;

/// Across frames, reuse images up to four times the rounded request's area.
/// Nearby sizes still share storage without small effects keeping large images alive.
const REUSE_AREA: u64 = 4;

/// Frames an unused image survives before it is freed.
const IDLE_FRAMES: u64 = 32;

/// A float image kept across frames, holding blurred grid cells.
pub(super) struct CacheImage {
    pub image: EffectImage,
    /// Grid cell of texel (0, 0) and cells in use.
    pub cells: [i32; 2],
    pub size: [i32; 2],
    /// Whether a pass wrote it, so later passes preserve its texels.
    pub written: bool,
}

/// Effect images of one canvas, reused across frames.
#[derive(Default)]
pub(super) struct EffectImages {
    /// Gaussian coefficients shared by this canvas's filter and reconstruction passes.
    pub kernels: Kernels,
    images: Vec<EffectImage>,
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
        self.frame += 1;
        let frame = self.frame;
        self.images.retain(|image| image.used + IDLE_FRAMES > frame);
        self.reap_completed();
    }

    /// Releases retired blur caches after the last submission completes.
    pub fn reap_completed(&mut self) {
        self.retired.clear();
    }

    /// Frees every image no request of this frame uses. The previous frame
    /// has completed.
    pub fn release_idle(&mut self) {
        let frame = self.frame;
        self.images.retain(|image| image.used == frame);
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
            .filter(|(_, image)| {
                (image.used != frame || image.reusable)
                    && image.kind == kind
                    && image.width >= width
                    && image.height >= height
                    // Same-frame recycling cannot extend the image's retention.
                    && (image.used == frame
                        || u64::from(image.width) * u64::from(image.height) <= area_limit)
            })
            .min_by_key(|(_, image)| image.allocation_bytes)
            .map(|(index, _)| index);

        let index = match free {
            Some(index) => index,
            None => {
                let image = EffectImage::new(graphics.clone(), kind, width, height)?;
                self.images.push(image);
                self.images.len() - 1
            }
        };

        self.images[index].used = frame;
        self.images[index].reusable = false;

        Ok(index)
    }

    /// The last reader was recorded. The next discard barrier orders its reads
    /// before the overwrite. Keep `used` current so idle cleanup cannot destroy
    /// storage referenced by the command buffer.
    pub fn recycle(&mut self, index: usize) {
        self.images[index].reusable = true;
    }

    pub fn get(&self, index: usize) -> &EffectImage {
        &self.images[index]
    }

    /// Bytes held by effect images and caches.
    pub fn bytes(&self) -> usize {
        let pool: usize = self.images.iter().map(EffectImage::bytes).sum();
        let caches: usize = self.caches.values().map(|cache| cache.image.bytes()).sum();

        pool + caches
    }

    /// Device allocations of pooled images, live caches and deferred cache releases.
    /// Separate from the legacy extent-size total above, which excludes retired caches.
    pub(super) fn allocations(&self) -> [usize; 3] {
        [
            self.images.iter().map(|image| image.allocation_bytes).sum(),
            self.caches
                .values()
                .map(|cache| cache.image.allocation_bytes)
                .sum(),
            self.retired
                .iter()
                .map(|cache| cache.image.allocation_bytes)
                .sum(),
        ]
    }

    pub(super) fn cache_memory(&self) -> impl Iterator<Item = (u32, (u32, u32), usize)> + '_ {
        self.caches.iter().map(|(&id, cache)| {
            let image = &cache.image;
            (id, (image.width, image.height), image.allocation_bytes)
        })
    }

    /// Makes cache `id` hold exactly `size` cells from `cells`. Returns true
    /// when its texels are new and must all be written.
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

        let image = EffectImage::new(
            graphics.clone(),
            Kind::Float,
            size[0] as u32,
            size[1] as u32,
        )?;
        let cache = CacheImage {
            image,
            cells,
            size,
            written: false,
        };

        self.retired.extend(self.caches.insert(id, cache));

        Ok(true)
    }

    pub fn cached(&self, id: u32) -> Option<&CacheImage> {
        self.caches.get(&id)
    }

    pub fn cached_mut(&mut self, id: u32) -> Option<&mut CacheImage> {
        self.caches.get_mut(&id)
    }

    /// Frees caches whose id `keep` rejects once this frame completes.
    pub fn retain_caches(&mut self, keep: impl Fn(u32) -> bool) {
        let dropped = self.caches.extract_if(|id, _| !keep(*id));
        self.retired.extend(dropped.map(|(_, cache)| cache));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recycled_images_keep_indices_and_do_not_allocate_again_within_a_frame() {
        let Ok(device) = crate::vk::Device::open(0) else {
            eprintln!("skipped: no Vulkan device");
            return;
        };
        let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
        let mut effects = EffectImages::default();
        effects.rewind();
        let large = effects.acquire(&graphics, Kind::Layer, 1024, 1024).unwrap();
        let preserved = effects.acquire(&graphics, Kind::Layer, 32, 32).unwrap();
        let handle = effects.get(large).image;
        effects.recycle(large);
        for _ in 0..8 {
            let reused = effects.acquire(&graphics, Kind::Layer, 32, 32).unwrap();
            assert_eq!(reused, large);
            assert_eq!(effects.get(reused).image, handle);
            effects.recycle(reused);
        }
        assert_eq!(effects.images.len(), 2);
        assert_ne!(effects.get(preserved).image, handle);
        effects.rewind();
        let small = effects.acquire(&graphics, Kind::Layer, 32, 32).unwrap();
        assert_eq!(small, preserved);
        let small_handle = effects.get(small).image;
        for _ in 0..IDLE_FRAMES {
            effects.rewind();
            let small = effects.acquire(&graphics, Kind::Layer, 32, 32).unwrap();
            assert_eq!(effects.get(small).image, small_handle);
        }
        assert_eq!(effects.images.len(), 1);
    }

    #[test]
    fn memory_breakdown_keeps_retired_cache_allocations_without_reaping() {
        let device = match crate::vk::Device::open(0) {
            Ok(device) => device,
            Err(error) => {
                eprintln!("skipped: no Vulkan device: {error}");
                return;
            }
        };
        let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
        let mut effects = EffectImages::default();
        let index = effects.acquire(&graphics, Kind::Layer, 13, 17).unwrap();
        let pooled = effects.images[index].allocation_bytes;
        effects.cache(&graphics, 9, [0, 0], [12, 16]).unwrap();
        let retired = effects.caches[&9].image.allocation_bytes;
        effects.cache(&graphics, 9, [0, 0], [13, 17]).unwrap();
        let cached = effects.caches[&9].image.allocation_bytes;
        assert!(pooled > 0 && cached > 0 && retired > 0);
        for _ in 0..2 {
            assert_eq!(effects.allocations(), [pooled, cached, retired]);
            assert_eq!(
                effects.cache_memory().collect::<Vec<_>>(),
                [(9, (13, 17), cached)]
            );
            assert_eq!(
                effects.bytes(),
                effects.images[index].bytes() + effects.caches[&9].image.bytes()
            );
        }
        assert_eq!(
            (
                effects.images.len(),
                effects.caches.len(),
                effects.retired.len()
            ),
            (1, 1, 1)
        );
    }
}
