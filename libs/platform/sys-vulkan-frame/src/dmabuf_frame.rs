//! Per-frame use of client dma-bufs: wait on their write fences, acquire them
//! from the foreign queue family, release them after the pass, and publish the
//! frame as their implicit read fence.
use super::constants::{VK_ACCESS_SHADER_READ_BIT, VK_IMAGE_LAYOUT_GENERAL};
use super::dmabuf_texture::DmabufTexture;
use super::external::{FOREIGN_FAMILY, import_wait};
use super::ffi::*;
use super::profile_fences::Dependency;
use super::texture::color_range;
use super::ycbcr::YcbcrPipelines;
use super::{QuadPipelines, Uploads, check};
use std::io::Result;
use std::os::fd::{AsFd, BorrowedFd};
use std::ptr::null;
use std::rc::Rc;
use stilra_sys_dmabuf::dmabuf::sync_file_ready;
mod wait;

/// `VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT`: the only stage reading client images.
pub const FRAGMENT_SHADER: u32 = 0x80;

/// `VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT`.
const BOTTOM_OF_PIPE: u32 = 0x2000;

/// What the frame waits on before sampling a client dma-buf.
#[derive(Clone, Copy)]
pub enum WriteFence<'a> {
    /// The dma-buf's implicit write fences.
    Implicit,
    /// The client's explicit acquire fence (a sync_file), or `None` once it
    /// signaled; implicit fences are ignored.
    Explicit(Option<BorrowedFd<'a>>),
}

/// Draw parameters for a sampled dma-buf.
///
/// ```text
/// use stilra_sys_vulkan::vk::{DmabufDraw, WriteFence};
/// let draw = DmabufDraw {
///     alpha: true,
///     signal_gain: 1.,
///     writes: WriteFence::Implicit,
///     crop: None,
///     linear: false,
/// };
/// assert!(draw.alpha);
/// ```
pub struct DmabufDraw<'a> {
    /// Whether the source carries premultiplied alpha.
    pub alpha: bool,
    /// Electrical RGB gain, independent of coverage.
    pub signal_gain: f32,
    /// Synchronization for client writes.
    pub writes: WriteFence<'a>,
    /// Packed RGB source rectangle [x, y, width, height] in buffer pixels.
    pub crop: Option<[i32; 4]>,
    /// Filter between texels, for an RGB image drawn at another size. Ignored where
    /// [`DmabufTexture::filters_linear`] is false.
    pub linear: bool,
}

pub struct Entry {
    id: u32,
    pub acquired: usize,
    set: Handle,
    signal_gain: f32,
    crop: [i32; 4],
}

pub struct Binding<'a> {
    pub(crate) set: Handle,
    pub ycbcr: Option<&'a YcbcrPipelines>,
    pub height: u32,
    pub signal_gain: f32,
    pub crop: [i32; 4],
}

impl Binding<'_> {
    /// An uncropped packed RGB binding.
    ///
    /// # Safety
    ///
    /// `set` must be a live set of the canvas that draws it, sampling an image in `GENERAL`.
    #[inline]
    pub unsafe fn plain(set: Handle) -> Self {
        Self {
            set,
            ycbcr: None,
            height: 0,
            signal_gain: 1.0,
            crop: [0; 4],
        }
    }

    /// The sampled set; its texture owns it.
    #[inline]
    pub fn set(&self) -> Handle {
        self.set
    }
}

/// Device objects for fence waits, created at the first dma-buf frame.
struct Sync {
    graphics: Rc<QuadPipelines>,
    functions: CopyFns,
    /// Binary semaphores carrying client write fences; reused every frame.
    semaphores: Vec<Handle>,
}

pub struct Acquired {
    texture: DmabufTexture,
    pub waited_implicit: bool,
}

/// Client dma-bufs drawn by the frame being recorded or in flight.
#[derive(Default)]
pub struct DmabufFrame {
    sync: Option<Sync>,
    /// Surface id, acquired texture index and the descriptor set its quads bind.
    pub entries: Vec<Entry>,
    /// Texture ids recently bound via `Uploads::dmabuf` (persists across frames).
    sampled: Vec<u32>,
    /// Unique dma-buf textures acquired from the foreign queue family this frame.
    pub acquired: Vec<Acquired>,
    /// Semaphores of `sync` the submission waits on, from the front.
    waiting: usize,
    /// Wait stage per waited semaphore; including the ownership acquire.
    stages: Vec<u32>,
    pub profile_dependencies: Vec<Dependency>,
    /// Unready client write fences this frame waits on, for pacing.
    pub client_waits: Vec<std::os::fd::OwnedFd>,
    pub profile: bool,
}

impl DmabufFrame {
    #[inline]
    pub fn is_sampled(&self, id: u32) -> bool {
        self.sampled.contains(&id)
    }

    #[inline]
    pub fn forget_sampled(&mut self, id: u32) {
        self.sampled.retain(|&entry| entry != id);
    }

    /// The device finished this frame. Keep dependency records for the profiler,
    /// but release image references even when no later frame resets the command.
    #[inline]
    pub fn complete(&mut self) {
        self.entries.clear();
        self.acquired.clear();
    }

    /// Forgets the previous frame's textures. Call only after it completed.
    #[inline]
    pub fn rewind(&mut self) {
        self.entries.clear();
        self.acquired.clear();
        self.stages.clear();
        self.waiting = 0;
        self.profile_dependencies.clear();
        self.client_waits.clear();
    }

    /// Descriptor set of the dma-buf drawn as surface `id` this frame, and the
    /// Y'CbCr pipelines it is drawn with.
    pub fn binding(&self, id: u32) -> Option<Binding<'_>> {
        self.entries
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| {
                let texture = &self.acquired[entry.acquired].texture.imported();
                Binding {
                    set: entry.set,
                    ycbcr: texture.ycbcr(),
                    height: texture.height(),
                    signal_gain: entry.signal_gain,
                    crop: entry.crop,
                }
            })
    }

    /// Semaphores and stage masks the frame's submission waits on.
    #[inline]
    pub fn waits(&self) -> (&[Handle], &[u32]) {
        let semaphores = self.sync.as_ref().map_or(&[][..], |sync| &sync.semaphores);
        (&semaphores[..self.waiting], &self.stages)
    }

    /// Records the release of every drawn dma-buf back to its foreign owner.
    /// Call outside a render pass, after the last draw.
    /// # Safety
    /// `command` is a recording buffer of `graphics`' device, outside a render pass.
    pub unsafe fn release(&self, graphics: &QuadPipelines, command: Handle) {
        for acquired in &self.acquired {
            let image = &acquired.texture.imported().image();
            let barrier = ImageMemoryBarrier {
                src_access_mask: VK_ACCESS_SHADER_READ_BIT,
                old_layout: VK_IMAGE_LAYOUT_GENERAL,
                new_layout: VK_IMAGE_LAYOUT_GENERAL,
                src_queue_family_index: image.family(),
                dst_queue_family_index: FOREIGN_FAMILY,
                image: image.image(),
                subresource_range: color_range(),
                ..Default::default()
            };

            // SAFETY: recording outside a render pass on the owning queue; the
            // frame acquired this image in GENERAL layout.
            unsafe {
                record(
                    graphics,
                    command,
                    (FRAGMENT_SHADER, BOTTOM_OF_PIPE),
                    &barrier,
                )
            };
        }
    }

    /// Publishes `completion` as an implicit read fence on every drawn dma-buf,
    /// so client writes wait for the frame.
    #[inline]
    pub fn publish(&self, completion: BorrowedFd<'_>) -> Result<()> {
        let mut result = Ok(());
        for acquired in &self.acquired {
            result = result.and(
                acquired
                    .texture
                    .imported()
                    .image()
                    .storage
                    .publish(completion),
            );
        }
        result
    }
}

/// Records one image barrier between the `(source, destination)` stages.
///
/// # Safety
///
/// `command` must be recording outside a render pass, and `barrier.image`
/// must be in `barrier.old_layout` when the barrier executes.
unsafe fn record(
    graphics: &QuadPipelines,
    command: Handle,
    stages: (u32, u32),
    barrier: &ImageMemoryBarrier,
) {
    // SAFETY: upheld by the caller; no memory or buffer barriers are passed.
    unsafe {
        (graphics.functions().barrier)(
            command,
            stages.0,
            stages.1,
            0,
            0,
            null(),
            0,
            null(),
            1,
            barrier,
        )
    };
}

impl Uploads<'_> {
    /// Draws surface `id` from `texture` this frame instead of an uploaded
    /// texture. The submission waits on the client's pending writes on the GPU,
    /// and the frame becomes the dma-buf's implicit read fence.
    pub fn dmabuf(&mut self, id: u32, texture: &DmabufTexture, draw: DmabufDraw<'_>) -> Result<()> {
        let canvas = &mut self.canvas;

        if !Rc::ptr_eq(canvas.device(), texture.imported().graphics().device()) {
            return Err(std::io::Error::other(
                "dma-buf belongs to another Vulkan device",
            ));
        }

        let existing = canvas
            .dmabufs
            .acquired
            .iter()
            .position(|acquired| std::ptr::eq(acquired.texture.imported(), texture.imported()));
        let waited_implicit =
            existing.is_some_and(|index| canvas.dmabufs.acquired[index].waited_implicit);
        let is_implicit = matches!(draw.writes, WriteFence::Implicit);
        let graphics = canvas.graphics.clone();

        if matches!(draw.writes, WriteFence::Explicit(Some(_))) || (is_implicit && !waited_implicit)
        {
            canvas
                .dmabufs
                .wait_for_writes(&graphics, texture, draw.writes, id)?;
        }

        canvas.remove_texture(id);
        if !canvas.dmabufs.sampled.contains(&id) {
            canvas.dmabufs.sampled.push(id);
        }
        let acquired = if let Some(index) = existing {
            if is_implicit {
                canvas.dmabufs.acquired[index].waited_implicit = true;
            }
            index
        } else {
            let image = &texture.imported().image();
            let barrier = ImageMemoryBarrier {
                dst_access_mask: VK_ACCESS_SHADER_READ_BIT,
                old_layout: VK_IMAGE_LAYOUT_GENERAL,
                new_layout: VK_IMAGE_LAYOUT_GENERAL,
                src_queue_family_index: FOREIGN_FAMILY,
                dst_queue_family_index: image.family(),
                image: image.image(),
                subresource_range: color_range(),
                ..Default::default()
            };

            // SAFETY: the upload phase records outside a render pass. The foreign
            // owner left the image in GENERAL layout; the wait above covers the
            // ownership transfer before the fragment shader samples it.
            unsafe {
                record(
                    &graphics,
                    canvas.slot.command(),
                    (super::external::PRODUCER_FENCE_WAIT_STAGE, FRAGMENT_SHADER),
                    &barrier,
                )
            };

            let index = canvas.dmabufs.acquired.len();
            canvas.dmabufs.acquired.push(Acquired {
                texture: texture.clone(),
                waited_implicit: is_implicit,
            });
            index
        };

        let entry = Entry {
            id,
            acquired,
            set: texture.imported().set(draw.alpha, draw.linear),
            signal_gain: draw.signal_gain,
            crop: draw.crop.unwrap_or_default(),
        };
        if let Some(existing) = canvas
            .dmabufs
            .entries
            .iter_mut()
            .find(|existing| existing.id == id)
        {
            *existing = entry;
        } else {
            canvas.dmabufs.entries.push(entry);
        }

        Ok(())
    }
}

impl Drop for Sync {
    fn drop(&mut self) {
        let device = &self.graphics.device();

        // SAFETY: the canvas drops its command slot first, which drains every
        // submission that waited on these semaphores.
        unsafe {
            for semaphore in &self.semaphores {
                (device.functions().drop_semaphore)(device.device(), *semaphore, null());
            }
        }
    }
}
