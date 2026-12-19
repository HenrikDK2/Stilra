//! Client-independent CPU pixels imported as transfer buffers.
//!
//! A surface's pixel pages become a Vulkan buffer through host-pointer import, so a
//! texture upload is one GPU copy from those pages: no second CPU copy into staging.
use super::canvas::{Area, Canvas};
use super::ffi::*;
use super::upload::Uploads;
use super::upload_region::imported_copy_region;
use super::{QuadPipelines, check};
use std::cell::Cell;
use std::io::{Error, Result};
use std::ptr::{from_mut, from_ref, null, null_mut};
use std::rc::Rc;
use stilra_sys::memory::{PixelPin, PixelRead, orphaned_pixel_bytes};

/// `VK_BUFFER_USAGE_TRANSFER_SRC_BIT`.
const BUFFER_USAGE_TRANSFER_SRC: u32 = 0x1;
/// `VK_IMAGE_LAYOUT_GENERAL`.
const IMAGE_LAYOUT_GENERAL: u32 = 1;
/// `VK_EXTERNAL_MEMORY_HANDLE_TYPE_HOST_ALLOCATION_BIT_EXT`.
const HOST_ALLOCATION: u32 = 0x80;
/// `VK_EXTERNAL_MEMORY_FEATURE_IMPORTABLE_BIT`.
const FEATURE_IMPORTABLE: u32 = 0x4;
/// `VK_EXTERNAL_MEMORY_FEATURE_DEDICATED_ONLY_BIT`.
const DEDICATED_ONLY: u32 = 0x1;
/// `VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT`.
const HOST_COHERENT_MEMORY: u32 = 0x2 | 0x4;

/// A pinned pixel region and the buffer that aliases its pages.
pub(super) struct HostPixels {
    graphics: Rc<QuadPipelines>,
    buffer: Handle,
    memory: Handle,
    /// Keeps the pages mapped until the last submission using the buffer completes.
    pin: PixelPin,
    last_recording: Cell<u64>,
    /// Held from recording a transfer until its submission completes: the owner's CPU
    /// writes copy the pixels to fresh pages instead of racing the device's reads.
    read: Cell<Option<PixelRead>>,
}

impl HostPixels {
    /// Imports `pin` as one transfer buffer. Fails when the device cannot
    /// import pages aligned at less than its minimum import alignment.
    pub(super) fn import(graphics: &Rc<QuadPipelines>, pin: &PixelPin, usage: u32) -> Result<Self> {
        let device = &graphics.device;

        if !device.host_import {
            return Err(Error::other("host pointer import unsupported"));
        }

        let alignment = host_alignment(graphics, usage)?;
        // SAFETY: Linux getpagesize has no preconditions and returns a positive power of two.
        let page = unsafe { getpagesize() } as usize;

        if alignment > page || !pin.address().is_multiple_of(alignment) {
            return Err(Error::other("pixel pages are not importable"));
        }

        // Anonymous mappings cover whole pages, so the rounded span is mapped.
        let size = pin.len().next_multiple_of(page);
        let mut pixels = Self {
            graphics: graphics.clone(),
            buffer: null_mut(),
            memory: null_mut(),
            pin: pin.clone(),
            last_recording: Cell::new(0),
            read: Cell::new(None),
        };

        let external = ExternalMemoryBufferCreateInfo {
            handle_types: HOST_ALLOCATION,
            ..Default::default()
        };

        let info = BufferCreateInfo {
            p_next: from_ref(&external).cast(),
            size: size as u64,
            usage,
            ..Default::default()
        };

        let host = HostPixelFns::load(device.instance.functions.device_proc, device.device)?;
        let functions = &graphics.functions;
        let mut requirements = MemoryRequirements::default();
        let mut types = MemoryHostPointerPropertiesEXT::default();

        // SAFETY: the extension is enabled, the buffer parameters were checked above, and
        // the pinned pages stay mapped for the lifetime of `pixels`.
        unsafe {
            check(
                (functions.create_buffer)(device.device, &info, null(), &mut pixels.buffer),
                "vkCreateBuffer",
            )?;
            (functions.buffer_requirements)(device.device, pixels.buffer, &mut requirements);
            check(
                (host.host_props)(
                    device.device,
                    HOST_ALLOCATION,
                    pin.address() as Handle,
                    &mut types,
                ),
                "vkGetMemoryHostPointerPropertiesEXT",
            )?;
        }

        let import = ImportMemoryHostPointerInfoEXT {
            handle_type: HOST_ALLOCATION,
            p_host_pointer: pin.address() as *mut std::ffi::c_void,
            ..Default::default()
        };

        requirements.memory_type_bits &= types.memory_type_bits;
        if requirements.size > size as u64 {
            return Err(Error::other(
                "pixel mapping too short for buffer requirements",
            ));
        }
        requirements.size = size as u64;
        pixels.memory = graphics.allocate_memory_preferred(
            requirements,
            HOST_COHERENT_MEMORY,
            HOST_COHERENT_MEMORY,
            from_ref(&import).cast(),
            super::Category::Staging,
        )?;

        // SAFETY: compatible host-visible memory, retained until buffer destruction.
        unsafe {
            check(
                (functions.bind_buffer)(device.device, pixels.buffer, pixels.memory, 0),
                "vkBindBufferMemory",
            )?;
        }

        Ok(pixels)
    }

    pub(super) fn recorded(&self, recording: u64) -> bool {
        self.last_recording.get() == recording
    }

    /// The buffer for a transfer recorded now; the pages count as device-read until
    /// [`HostPixels::settle`] after the submission completes.
    pub(super) fn buffer(&self, recording: u64) -> Handle {
        self.last_recording.set(recording);
        let read = self.read.take().unwrap_or_else(|| self.pin.device_read());
        self.read.set(Some(read));
        self.buffer
    }

    /// Every submission that used the buffer completed: owner writes may land in place.
    pub(super) fn settle(&self) {
        drop(self.read.take());
    }
}

impl Drop for HostPixels {
    fn drop(&mut self) {
        let device = self.graphics.device.device;
        let functions = &self.graphics.functions;

        // SAFETY: the owner drains the submission first. Missing handles are null.
        unsafe {
            (functions.destroy_buffer)(device, self.buffer, null());
            super::alloc_tag::release(self.memory);
            (functions.free_memory)(device, self.memory, null());
        }
    }
}

/// Minimum alignment of imported host pointers, or an error when buffers cannot import.
fn host_alignment(graphics: &QuadPipelines, usage: u32) -> Result<usize> {
    let device = &graphics.device;
    let query = PhysicalDeviceExternalBufferInfo {
        usage,
        handle_type: HOST_ALLOCATION,
        ..Default::default()
    };

    let mut caps = ExternalBufferProperties::default();
    let mut host = PhysicalDeviceExternalMemoryHostPropertiesEXT::default();
    let mut props = PhysicalDeviceProperties2 {
        p_next: from_mut(&mut host).cast(),
        ..Default::default()
    };

    // SAFETY: `host_import` implies the extension is enabled; outputs are live writable storage.
    unsafe {
        (device.instance.functions.external_buffer)(device.physical, &query, &mut caps);
        (device.instance.functions.properties)(device.physical, &mut props);
    }

    let features = caps.external_memory_properties.external_memory_features;

    // This path does not create dedicated allocations.
    if features & FEATURE_IMPORTABLE == 0 || features & DEDICATED_ONLY != 0 {
        return Err(Error::other("host buffer import unsupported"));
    }

    Ok(host.min_imported_host_pointer_alignment as usize)
}

unsafe extern "C" {
    fn getpagesize() -> i32;
}

impl Canvas {
    /// Frees orphaned imports, retaining any used by the current recording.
    pub(super) fn retire_orphaned_pixels(&mut self) {
        // The owner accounts for an orphan before releasing its reference; it
        // stays counted until the last pin releases the mapping.
        if self.pixels.is_empty() || orphaned_pixel_bytes() == 0 {
            return;
        }

        let recording = self.recording;
        let retired = &mut self.retired_pixels;

        retired.extend(
            self.pixels
                .extract_if(|_, pixels| pixels.pin.is_orphaned())
                .map(|(_, pixels)| pixels)
                .filter(|pixels| pixels.recorded(recording)),
        );
    }

    /// Drops orphaned imports immediately once no GPU submission is in flight, after
    /// ending the device reads of the cached imports.
    pub(super) fn drop_orphaned_pixels(&mut self) {
        self.pixels.values().for_each(HostPixels::settle);

        if !self.pixels.is_empty() && orphaned_pixel_bytes() != 0 {
            self.pixels.retain(|_, pixels| !pixels.pin.is_orphaned());
        }
    }
}

impl Uploads<'_> {
    /// Copies `rect` of texture `id` on the GPU straight from `pin`, whose rows
    /// start `offset` bytes in and lie `stride` bytes apart. Returns false, recording
    /// nothing, when the device cannot import the pages or the texture is not 32-bit.
    pub fn write_pinned(
        &mut self,
        id: u32,
        rect: Area,
        pin: &PixelPin,
        offset: usize,
        stride: usize,
    ) -> Result<bool> {
        let canvas = &mut self.canvas;
        let texture = canvas
            .textures
            .get(&id)
            .ok_or_else(|| Error::other("unknown texture"))?;
        if texture.pixel_bytes != 4 || canvas.host_pixels_failed {
            return Ok(false);
        }
        let size = texture.logical_size();
        let Some(copy) = imported_copy_region(rect, size, pin.len() as u64, offset, stride) else {
            return Ok(false);
        };

        let current = canvas
            .pixels
            .get(&id)
            .is_some_and(|pixels| pixels.pin.same_pages(pin));

        if !current {
            // A moved viewport can select a different span of the same
            // mapping. Release the old import before importing overlapping
            // pages. Use staging if this recording still needs the old view.
            if let Some(old) = canvas.pixels.get(&id)
                && old.pin.same_mapping(pin)
                && !old.recorded(canvas.recording)
            {
                canvas.pixels.remove(&id);
            }
            // Only a cache miss reaches this check. A previous binding can
            // still be live under a different id or retired by this frame.
            if canvas
                .pixels
                .values()
                .chain(&canvas.retired_pixels)
                .any(|old| old.pin.same_mapping(pin))
            {
                return Ok(false);
            }
            match HostPixels::import(&canvas.target.graphics, pin, BUFFER_USAGE_TRANSFER_SRC) {
                Ok(pixels) => {
                    canvas.retired_pixels.extend(
                        canvas
                            .pixels
                            .insert(id, pixels)
                            .filter(|old| old.recorded(canvas.recording)),
                    );
                }
                Err(_) => {
                    canvas.host_pixels_failed = true;
                    return Ok(false);
                }
            }
        }

        let texture = &canvas.textures[&id];
        let source = &canvas.pixels[&id];
        let Some(copy) = texture.place(copy) else {
            return Ok(true);
        };

        canvas.before_upload();

        // SAFETY: the region is in bounds of the imported pages and the texture. The
        // canvas retains both until the submission completes.
        unsafe {
            (canvas.target.graphics.functions.upload)(
                canvas.slot.command,
                source.buffer(canvas.recording),
                texture.image(canvas.recording),
                IMAGE_LAYOUT_GENERAL,
                1,
                &copy,
            )
        };

        canvas
            .commits
            .stats
            .pinned(id, rect.width as usize * rect.height as usize * 4);

        Ok(true)
    }
}

#[cfg(test)]
mod tests;
