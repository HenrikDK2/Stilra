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
use stilra_sys_dmabuf::dmabuf::{Access, export_sync_file, import_sync_file, sync_file_ready};

#[cfg(test)]
mod tests;

/// `VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT`: the only stage reading client images.
pub(super) const FRAGMENT_SHADER: u32 = 0x80;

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

struct Entry {
    id: u32,
    acquired: usize,
    set: Handle,
    signal_gain: f32,
    crop: [i32; 4],
}

pub(super) struct Binding<'a> {
    pub set: Handle,
    pub ycbcr: Option<&'a YcbcrPipelines>,
    pub height: u32,
    pub signal_gain: f32,
    pub crop: [i32; 4],
}

/// Device objects for fence waits, created at the first dma-buf frame.
struct Sync {
    graphics: Rc<QuadPipelines>,
    functions: CopyFns,
    /// Binary semaphores carrying client write fences; reused every frame.
    semaphores: Vec<Handle>,
}

struct Acquired {
    texture: DmabufTexture,
    waited_implicit: bool,
}

/// Client dma-bufs drawn by the frame being recorded or in flight.
#[derive(Default)]
pub(super) struct DmabufFrame {
    sync: Option<Sync>,
    /// Surface id, acquired texture index and the descriptor set its quads bind.
    entries: Vec<Entry>,
    /// Texture ids recently bound via `Uploads::dmabuf` (persists across frames).
    sampled: Vec<u32>,
    /// Unique dma-buf textures acquired from the foreign queue family this frame.
    acquired: Vec<Acquired>,
    /// Semaphores of `sync` the submission waits on, from the front.
    waiting: usize,
    /// Wait stage per waited semaphore; all `FRAGMENT_SHADER`.
    stages: Vec<u32>,
    pub profile_dependencies: Vec<Dependency>,
    /// Unready client write fences this frame waits on, for pacing.
    pub client_waits: Vec<std::os::fd::OwnedFd>,
    pub profile: bool,
}

impl DmabufFrame {
    pub fn is_sampled(&self, id: u32) -> bool {
        self.sampled.contains(&id)
    }

    pub fn forget_sampled(&mut self, id: u32) {
        self.sampled.retain(|&entry| entry != id);
    }

    /// The device finished this frame. Keep dependency records for the profiler,
    /// but release image references even when no later frame resets the command.
    pub fn complete(&mut self) {
        self.entries.clear();
        self.acquired.clear();
    }

    /// Forgets the previous frame's textures. Call only after it completed.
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
                let texture = &self.acquired[entry.acquired].texture.0;
                Binding {
                    set: entry.set,
                    ycbcr: texture.ycbcr(),
                    height: texture.height,
                    signal_gain: entry.signal_gain,
                    crop: entry.crop,
                }
            })
    }

    /// Semaphores and stage masks the frame's submission waits on.
    pub fn waits(&self) -> (&[Handle], &[u32]) {
        let semaphores = self.sync.as_ref().map_or(&[][..], |sync| &sync.semaphores);
        (&semaphores[..self.waiting], &self.stages)
    }

    /// Makes the next submission wait for the client's pending writes to
    /// `texture`. Signalled fences cost no semaphore.
    fn wait_for_writes(
        &mut self,
        graphics: &Rc<QuadPipelines>,
        texture: &DmabufTexture,
        writes: WriteFence<'_>,
        surface: u32,
    ) -> Result<()> {
        let fence = match writes {
            WriteFence::Implicit => export_sync_file(texture.0.fd(), Access::Read)?,
            WriteFence::Explicit(Some(fence)) => fence.try_clone_to_owned()?,
            WriteFence::Explicit(None) => return Ok(()),
        };

        if sync_file_ready(fence.as_fd())? {
            return Ok(());
        }

        // opt-switch: owner=lead since=2026-12-16
        if stilra_sys::opt!("lead-excl-client-wait") && self.client_waits.len() < 8 {
            stilra_sys::opt_active!("lead-excl-client-wait");
            self.client_waits.extend(fence.try_clone().ok());
        }

        let dependency =
            (self.profile && self.profile_dependencies.len() < 32).then(|| Dependency {
                surface,
                observed_ns: stilra_sys::time::monotonic_ns(),
                fence: fence.try_clone().ok(),
            });

        if self.sync.is_none() {
            let device = &graphics.device;
            let functions = CopyFns::load(device.instance.functions.device_proc, device.device)?;

            self.sync = Some(Sync {
                graphics: graphics.clone(),
                functions,
                semaphores: Vec::new(),
            });
        }

        let sync = self.sync.as_mut().expect("created above");
        let device = &sync.graphics.device;

        if self.waiting == sync.semaphores.len() {
            let mut semaphore = std::ptr::null_mut();

            // SAFETY: create info and output live through the call; `Sync`
            // destroys the semaphore after the canvas drained its submissions.
            unsafe {
                check(
                    (device.functions.semaphore)(
                        device.device,
                        &SemaphoreCreateInfo::default(),
                        null(),
                        &mut semaphore,
                    ),
                    "vkCreateSemaphore",
                )?;
            }

            sync.semaphores.push(semaphore);
        }

        import_wait(
            device,
            &sync.functions,
            sync.semaphores[self.waiting],
            fence,
        )?;
        self.waiting += 1;
        self.stages.push(FRAGMENT_SHADER);
        self.profile_dependencies.extend(dependency);

        Ok(())
    }

    /// Records the release of every drawn dma-buf back to its foreign owner.
    /// Call outside a render pass, after the last draw.
    pub fn release(&self, graphics: &QuadPipelines, command: Handle) {
        for acquired in &self.acquired {
            let image = &acquired.texture.0.image;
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
    pub fn publish(&self, completion: BorrowedFd<'_>) {
        for acquired in &self.acquired {
            // Best effort: the buffer stays unreleased until the frame completes,
            // so a failed import only loses protection against misbehaving clients.
            let _ = import_sync_file(acquired.texture.0.fd(), Access::Read, completion);
        }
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
        (graphics.functions.barrier)(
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

        canvas.remove_texture(id);
        if !canvas.dmabufs.sampled.contains(&id) {
            canvas.dmabufs.sampled.push(id);
        }

        let existing = canvas
            .dmabufs
            .acquired
            .iter()
            .position(|acquired| Rc::ptr_eq(&acquired.texture.0, &texture.0));
        let waited_implicit =
            existing.is_some_and(|index| canvas.dmabufs.acquired[index].waited_implicit);
        let is_implicit = matches!(draw.writes, WriteFence::Implicit);
        let graphics = canvas.target.graphics.clone();

        if matches!(draw.writes, WriteFence::Explicit(Some(_))) || (is_implicit && !waited_implicit)
        {
            canvas
                .dmabufs
                .wait_for_writes(&graphics, texture, draw.writes, id)?;
        }

        let acquired = if let Some(index) = existing {
            if is_implicit {
                canvas.dmabufs.acquired[index].waited_implicit = true;
            }
            index
        } else {
            let image = &texture.0.image;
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
            // fragment stage this acquire synchronizes with.
            unsafe {
                record(
                    &graphics,
                    canvas.slot.command,
                    (FRAGMENT_SHADER, FRAGMENT_SHADER),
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
            set: texture.0.set(draw.alpha, draw.linear),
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
        let device = &self.graphics.device;

        // SAFETY: the canvas drops its command slot first, which drains every
        // submission that waited on these semaphores.
        unsafe {
            for semaphore in &self.semaphores {
                (device.functions.drop_semaphore)(device.device, *semaphore, null());
            }
        }
    }
}
