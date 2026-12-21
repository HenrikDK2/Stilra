//! Ten-bit PQ copies of sampled surfaces for host readers. Half-float dma-bufs
//! have no host reader: SHADOW renders them as premultiplied A2R10G10B10 PQ
//! codes into a ten-bit target in the frame that samples them, and the frame
//! copies the target into a persistent host-visible buffer.
use super::constants::{
    VK_ACCESS_MEMORY_WRITE_BIT, VK_IMAGE_LAYOUT_GENERAL, VK_QUEUE_FAMILY_IGNORED,
};
use super::ffi::*;
use super::hdr_pipelines::OutputPipeline;
use super::shadow::draw;
use super::staging::Staging;
use super::texture::{Texture, color_range, record_image_barrier};
use super::upload_region::region_copy;
use super::{Area, Canvas, Format, Uploads};
use crate::shaders;
use std::collections::HashMap;
use std::io::Result;

/// `VK_ACCESS_TRANSFER_READ_BIT` from vulkan_core.h.
const VK_ACCESS_TRANSFER_READ_BIT: u32 = 0x800;

/// `VK_BUFFER_USAGE_TRANSFER_DST_BIT` from vulkan_core.h.
const VK_BUFFER_USAGE_TRANSFER_DST_BIT: u32 = 0x2;

/// Bytes per A2R10G10B10 word.
const BYTES_PER_CODE: usize = 4;

/// One surface's ten-bit target and its host copy.
struct Read {
    target: Texture,
    staging: Staging,
    /// Recording that copied the target into `staging`, until taken.
    recording: Option<u64>,
    /// That recording was submitted.
    submitted: bool,
}

/// Ten-bit copies by surface id, and replaced ones the in-flight frame may use.
#[derive(Default)]
pub(super) struct PqReads {
    reads: HashMap<u32, Read>,
    retired: Vec<Read>,
}

impl PqReads {
    /// The recording `recording` was submitted: its copies land when it completes.
    pub(super) fn submitted(&mut self, recording: u64) {
        for read in self.reads.values_mut() {
            read.submitted |= read.recording == Some(recording);
        }
    }

    /// Frees replaced copies. Call only after the previous frame completed.
    pub(super) fn reap(&mut self) {
        self.retired.clear();
    }

    /// Drops the copy of surface `id`; an in-flight frame keeps it until it completes.
    pub(super) fn forget(&mut self, id: u32) {
        self.retired.extend(self.reads.remove(&id));
    }
}

impl Uploads<'_> {
    /// Renders `source`, a dma-buf this frame samples or an uploaded texture, as
    /// premultiplied A2R10G10B10 PQ codes (SHADOW with a PQ `transform`) of
    /// `width` × `height` texels, and copies them for `Canvas::take_pq` under
    /// `id` once this frame completes.
    pub fn read_pq(
        &mut self,
        (source, id): (u32, u32),
        (width, height): (u32, u32),
        transform: &shaders::Color,
    ) -> Result<()> {
        let canvas = &mut *self.canvas;
        let reads = &mut canvas.pq_reads;

        if reads
            .reads
            .get(&id)
            .is_none_or(|read| !read.target.is_target(width, height))
        {
            let graphics = canvas.target.graphics.clone();
            let target = Texture::target_as(graphics.clone(), (width, height), Format::AR30)?;
            target.initialize(canvas.slot.command, canvas.recording);
            let bytes = width as usize * height as usize * BYTES_PER_CODE;
            let staging = Staging::readback(graphics, bytes, VK_BUFFER_USAGE_TRANSFER_DST_BIT)?;
            let read = Read {
                target,
                staging,
                recording: None,
                submitted: false,
            };

            reads.retired.extend(reads.reads.insert(id, read));
        }

        let mut read = canvas.pq_reads.reads.remove(&id).expect("ten-bit read");
        let drawn = draw(
            canvas,
            source,
            (&read.target, None),
            OutputPipeline::ShadowPq,
            transform,
        );

        // A failed draw leaves no copy to take.
        read.submitted = false;
        read.recording = drawn.is_ok().then(|| {
            canvas.record_pq_copy(&read.target, &read.staging);
            canvas.recording
        });
        canvas.pq_reads.reads.insert(id, read);
        drawn?;

        Ok(())
    }
}

impl Canvas {
    /// Packed A2R10G10B10 PQ rows that `Uploads::read_pq` copied for `id`, once
    /// their frame completed; each copy is taken once. Call after the frame's
    /// fence signals.
    pub fn take_pq(&mut self, id: u32) -> Result<Option<&[u8]>> {
        let ready = self
            .pq_reads
            .reads
            .get(&id)
            .is_some_and(|read| read.submitted && read.recording.is_some());

        if !ready {
            return Ok(None);
        }

        self.completed()?;
        let read = self.pq_reads.reads.get_mut(&id).expect("ready read");
        read.recording = None;
        read.submitted = false;
        let (width, height, _) = read.target.dimensions;
        let len = width as usize * height as usize * BYTES_PER_CODE;

        Ok(Some(&read.staging.dump_bytes()[..len]))
    }

    /// Records the copy of ten-bit `target` into `staging` and makes it host-readable.
    fn record_pq_copy(&self, target: &Texture, staging: &Staging) {
        let graphics = &self.target.graphics;
        let image = target.image(self.recording);
        let (width, height, _) = target.dimensions;
        let barrier = ImageMemoryBarrier {
            src_access_mask: VK_ACCESS_MEMORY_WRITE_BIT,
            dst_access_mask: VK_ACCESS_TRANSFER_READ_BIT,
            old_layout: VK_IMAGE_LAYOUT_GENERAL,
            new_layout: VK_IMAGE_LAYOUT_GENERAL,
            src_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
            dst_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
            image,
            subresource_range: color_range(),
            ..Default::default()
        };
        let copy = region_copy(
            0,
            0,
            Area {
                x: 0,
                y: 0,
                width,
                height,
            },
        );

        // SAFETY: recording outside any pass; the target stays in GENERAL, and
        // the whole-image copy fits the staging buffer sized for it.
        unsafe {
            record_image_barrier(graphics, self.slot.command, &barrier);
            (graphics.functions.download)(
                self.slot.command,
                image,
                VK_IMAGE_LAYOUT_GENERAL,
                staging.buffer,
                1,
                &copy,
            );
        }

        self.record_host_read_barrier();
    }
}
