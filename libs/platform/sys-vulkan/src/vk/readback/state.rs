//! Persistent capture readback state and region packing.
use super::super::ffi::BufferImageCopy;
use super::super::staging::Staging;
use super::super::upload_region::region_copy;
use super::super::{Area, LayerImage};
use super::{CapturePlanes, bytes, inside};
use std::io::{Error, Result};

/// The frame's download into host memory, for capture clients and frame dumps.
#[derive(Default)]
pub(in super::super) struct Readback {
    /// The scene, kept mapped between frames.
    pub(in super::super) staging: Option<Staging>,
    /// Bounds of what this submission writes to the mappings.
    pub(in super::super) area: Option<Area>,
    /// The submission that writes `area` was made.
    pub(in super::super) ready: bool,
    pub(super) scene_initialized: bool,
    pub(super) codes_initialized: bool,
    /// Packed BGRA regions. The same offsets drive transfer and host unpacking.
    pub(in super::super) copies: Vec<BufferImageCopy>,
    pub(in super::super) planes: CapturePlanes,
    pub(in super::super) codes: Option<Staging>,
    pub(super) codes_area: Option<Area>,
    /// Layers copied over the readback after the frame copy.
    pub(in super::super) patches: Vec<LayerImage>,
}

impl Readback {
    pub(in super::super) fn submitted(&mut self) {
        self.ready = self.area.is_some();
        self.scene_initialized |= self.ready;
        self.codes_initialized |= self.codes_area.is_some();
    }

    /// Forget the last frame's regions and keep the mappings.
    pub(in super::super) fn rewind(&mut self) {
        self.area = None;
        self.copies.clear();
        self.ready = false;
        self.codes_area = None;
        self.patches.clear();
    }

    /// Drop the mappings, which have the size of the output.
    pub(in super::super) fn release(&mut self) {
        self.scene_initialized = false;
        self.codes_initialized = false;
        self.staging = None;
        self.codes = None;
        self.ready = false;
        self.codes_area = None;
    }

    pub(in super::super) fn single(&mut self, area: Area) {
        self.copies.clear();
        self.copies.push(region_copy(0, 0, area));
    }

    /// Keep a single transfer command, packing each region into its own bytes.
    /// Even overlapping source rectangles then have disjoint destinations.
    pub(super) fn pack(&mut self, bounds: Area, regions: impl Iterator<Item = Area>) -> Result<()> {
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
