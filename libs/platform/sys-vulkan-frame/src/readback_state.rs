//! Persistent capture readback state and region packing.
use super::Area;
use super::effect_pool::EffectImages;
use super::ffi::BufferImageCopy;
use super::layers::EffectImage;
use super::staging::Staging;
use super::upload_region::region_copy;
use std::io::{Error, Result};

pub use stilra_sys_vulkan_api::vk::CapturePlanes;

/// Bytes per BGRA8 pixel or A2R10G10B10 code word.
pub const BYTES_PER_CODE: usize = 4;

/// A finished backdrop layer. Valid for the frame that recorded it.
#[must_use]
pub struct LayerImage {
    pub(crate) image: usize,
    pub(crate) area: Area,
    pub(crate) generation: u64,
}

impl LayerImage {
    /// # Safety
    /// `image` is the pool image of this frame holding the finished layer over `area`,
    /// and `generation` is that image's.
    #[inline]
    pub unsafe fn new(image: usize, area: Area, generation: u64) -> Self {
        Self {
            image,
            area,
            generation,
        }
    }

    /// The pool image of this layer. Fails once the image is no longer it.
    #[inline]
    pub fn source<'a>(&self, effects: &'a EffectImages) -> Result<&'a EffectImage> {
        let Area { width, height, .. } = self.area;

        effects
            .current(self.image, self.generation, width, height)
            .ok_or_else(|| Error::other("stale layer"))
    }

    #[inline]
    pub fn image(&self) -> usize {
        self.image
    }

    #[inline]
    pub fn area(&self) -> Area {
        self.area
    }
}

/// The frame's download into host memory, for capture clients and frame dumps.
#[derive(Default)]
pub struct Readback {
    /// The scene, kept mapped between frames.
    pub staging: Option<Staging>,
    /// Bounds of what this submission writes to the mappings.
    pub area: Option<Area>,
    /// The submission that writes `area` was made.
    pub ready: bool,
    pub scene_initialized: bool,
    pub codes_initialized: bool,
    /// Packed BGRA regions. The same offsets drive transfer and host unpacking.
    pub copies: Vec<BufferImageCopy>,
    pub planes: CapturePlanes,
    pub codes: Option<Staging>,
    pub codes_area: Option<Area>,
    /// Layers copied over the readback after the frame copy.
    pub patches: Vec<LayerImage>,
}

impl Readback {
    #[inline]
    pub fn submitted(&mut self) {
        self.ready = self.area.is_some();
        self.scene_initialized |= self.ready;
        self.codes_initialized |= self.codes_area.is_some();
    }

    /// Forget the last frame's regions and keep the mappings.
    #[inline]
    pub fn rewind(&mut self) {
        self.area = None;
        self.copies.clear();
        self.ready = false;
        self.codes_area = None;
        self.patches.clear();
    }

    /// Drop the mappings, which have the size of the output.
    #[inline]
    pub fn release(&mut self) {
        self.scene_initialized = false;
        self.codes_initialized = false;
        self.staging = None;
        self.codes = None;
        self.ready = false;
        self.codes_area = None;
    }

    #[inline]
    pub fn single(&mut self, area: Area) {
        self.copies.clear();
        self.copies.push(region_copy(0, 0, area));
    }

    /// Keep a single transfer command, packing each region into its own bytes.
    /// Even overlapping source rectangles then have disjoint destinations.
    pub fn pack(&mut self, bounds: Area, regions: impl Iterator<Item = Area>) -> Result<()> {
        self.copies.clear();
        let mut offset = 0;
        for region in regions {
            if !inside(region, bounds) {
                return Err(Error::other("readback region outside the damage"));
            }
            if bytes(region) >= bytes(bounds) - offset {
                self.single(bounds);
                return Ok(());
            }
            self.copies.push(region_copy(offset as u64, 0, region));
            offset += bytes(region);
        }
        if self.copies.len() < 2 {
            self.single(bounds);
        }
        Ok(())
    }
}

pub fn inside(area: Area, bounds: Area) -> bool {
    area.width != 0
        && area.height != 0
        && area.x >= bounds.x
        && area.y >= bounds.y
        && i64::from(area.x) + i64::from(area.width)
            <= i64::from(bounds.x) + i64::from(bounds.width)
        && i64::from(area.y) + i64::from(area.height)
            <= i64::from(bounds.y) + i64::from(bounds.height)
}

#[inline]
pub fn bytes(area: Area) -> usize {
    area.width as usize * area.height as usize * BYTES_PER_CODE
}
