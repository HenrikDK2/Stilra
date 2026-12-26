mod acquire;
mod coalesce;
mod fallback;
mod ready;

use super::{Image, commit::Commit};
#[cfg(feature = "unit-tests")]
use acquire::set_export_supported;
use acquire::{delayed_acquire, fence_timeout, pending_acquire};
pub(crate) use acquire::{gate_passed, wait_or};

use crate::commit::syncobj::{Acquire, FenceWaiter, ShownAcquire};
use crate::{commit::scaled::kept_size, state::State};

use std::{
    collections::VecDeque,
    io,
    os::fd::{AsFd, OwnedFd},
};

use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};

use stilra_sys::event::{Poll, Timer};
use stilra_sys_dmabuf::dmabuf::{Access, export_sync_file, sync_file_ready};
use stilra_sys_vulkan::vk::external::Copy;
pub(crate) const TOKEN: u64 = u64::MAX - 1;

/// A readable sync file wakes the loop. The Vulkan fence still has to make
/// the transfer visible on the host before taking the copy off the poll.
pub(super) fn host_copy_ready(copy: &Copy) -> io::Result<bool> {
    both_ready(sync_file_ready(copy.completion()), || {
        copy.pixels().map(|pixels| pixels.is_some())
    })
}

fn both_ready(
    completion: io::Result<bool>,
    host: impl FnOnce() -> io::Result<bool>,
) -> io::Result<bool> {
    if completion? { host() } else { Ok(false) }
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn a_ready_sync_file_can_still_wait_for_host_pixels() {
    assert!(!both_ready(Ok(false), || panic!("host polled before completion")).unwrap());
    assert!(!both_ready(Ok(true), || Ok(false)).unwrap());
    assert!(both_ready(Ok(true), || Ok(true)).unwrap());
    assert!(both_ready(Ok(true), || Err(io::Error::other("host fence failed"))).is_err());
}

/// Fenced GPU commits one client may keep queued across its surfaces.
const FENCED_PER_CLIENT: usize = 128;

#[derive(Default)]
pub(crate) struct Pending {
    pub(super) queue: VecDeque<Commit>,
    pub(super) fallback: fallback::Fallback,
    pub(super) retain_pixels: bool,
    /// The shown buffer's write fence timed out: nothing waits on its implicit fence.
    pub(crate) writes_dropped: bool,
    pub(crate) active_copy: Option<Copy>,
    /// `active_copy` imports the current buffer after it left a plane
    /// (`State::import_lease`); later commits queue behind it.
    pub(super) restoring: bool,
    pub(super) spare: Option<stilra_sys_vulkan::vk::external::HostBuffer>,
    /// Scratch of the Y'CbCr decode; allocated on the first YCbCr commit.
    pub(super) yuv: Option<wm_buffer::dmabuf::yuv::Decoding>,
    pub current: Option<WlBuffer>,
}

impl Pending {
    pub(crate) fn restoring(&self) -> bool {
        self.restoring
    }

    /// No commit waits here: the next one applies at once.
    pub(crate) fn idle(&self) -> bool {
        self.queue.is_empty() && !self.restoring
    }

    /// Bytes of the kept readback host buffer (profiler memory gauge).
    pub(crate) fn spare_bytes(&self) -> usize {
        self.spare
            .as_ref()
            .map_or(0, stilra_sys_vulkan::vk::external::HostBuffer::bytes)
    }
}

impl State {
    pub(crate) fn defer_dma(
        &mut self,
        index: usize,
        callbacks: Option<usize>,
        tree: Option<&std::rc::Rc<crate::commit::subsurfaces::Tree>>,
    ) -> bool {
        let Ok(acquire) = self.take_acquire(index) else {
            return true;
        };

        let surface = &mut self.surfaces[index];
        // opt-switch: owner=lead since=2026-12-16
        let gpu_fence = stilra_sys::opt!("gpu-implicit-fence");
        let (timing_blocked, plain) = timing_state(surface, tree.is_some());

        let acquire = if timing_blocked {
            acquire
        } else {
            let Some(acquire) = self.latch_with(index, acquire) else {
                return false;
            };

            acquire
        };

        // A large shm commit copies off the event loop and waits here like a fence.
        let shm_copy = self.start_shm_copy(index, plain);
        let surface = &mut self.surfaces[index];
        let image = surface
            .staged
            .buffer
            .as_set()
            .and_then(|buffer| buffer.data::<Image>());
        let sdr = !self.views.any_hdr(&self.render);
        let gpu = &mut self.render.gpu;
        let gpu_image = image.filter(|image| {
            image.map.is_none() && crate::gpu::dmabuf::needs_copy(gpu, surface, sdr)
        });
        let idle = !timing_blocked && surface.dma.queue.is_empty() && !surface.dma.restoring;

        // Vulkan samples a GPU buffer in place when the commit applies now: it waits on
        // a pending acquire fence itself.
        // With `gpu-implicit-fence` the commit waits for the fence instead, so the output
        // submit never waits on a client's unfinished GPU work.
        let gpu_reader = idle
            && gpu_image.is_none()
            && image.is_some_and(|image| image.map.is_none())
            && !gpu_fence;
        let (fence, shown) = pending_acquire(acquire, image, &self.sync.poll, gpu_reader);

        let fenceable = surface.mapped && surface.staged.buffer.as_set().is_some();
        let fence = match delayed_acquire(fence, self.clock.fake_kms && fenceable, &self.sync.poll)
        {
            Ok(fence) => fence,
            Err(_) => {
                surface
                    .obj
                    .post_error(0u32, "cannot acquire dma-buf write fence");
                return true;
            }
        };

        if surface.dma.queue.len() >= 64 {
            surface.obj.post_error(0u32, "too many deferred commits");
            return true;
        }

        // The copier waits on implicit fences only: behind a pending acquire point it
        // starts once the point signaled.
        let explicit = !matches!(shown, ShownAcquire::Implicit);
        let explicit_wait = explicit && fence.is_some();
        // The copy starts once the fence signaled or timed out: its submit shares the
        // renderer's queue, and a stuck producer fence would stall every later frame.
        let needs_copy = gpu_image.is_some() && (!idle || fence.is_some());

        if idle {
            if let Some(image) = gpu_image {
                // Pixels behind a plane lease were never imported.
                let size = kept_size((image.width, image.height), (self.w, self.h), false);
                surface.dma.retain_pixels = retains_pixels(surface, &self.render.gpu, size);
                if surface.dma.retain_pixels {
                    surface.show_acquire(shown);
                    return false;
                }

                if fence.is_none() {
                    surface.dma.active_copy = self.render.copier.start(
                        image,
                        surface.dma.spare.take(),
                        &self.sync.poll,
                        self.render.gpu.as_ref(),
                        !gate_passed(),
                    );
                }
            }

            if fence.is_none() && surface.dma.active_copy.is_none() && shm_copy.is_none() {
                surface.show_acquire(shown);
                return false;
            }
        }

        if fence.is_some() && self.fenced_commits(index) >= FENCED_PER_CLIENT {
            self.surfaces[index]
                .obj
                .post_error(0u32, "too many fenced commits");
            return true;
        }

        let surface = &mut self.surfaces[index];

        if explicit_wait {
            let event = crate::trace::Event::Number("syncobj-wait", surface.id.into());
            self.trace.push(event);
        }

        let mut commit = Commit::snapshot(surface, callbacks, fence, needs_copy, explicit);
        commit.fence_timeout = commit
            .fence
            .as_ref()
            .and_then(|_| fence_timeout(&self.sync.poll, &mut self.sync.fence_timer));
        commit.tree = tree.cloned();
        commit.shm_copy = shm_copy;
        commit.timing_blocked |= tree.is_some();
        commit.enqueue(surface, &mut self.sync.scheduler);

        true
    }

    /// Latches the commit for a KMS plane with its acquire fence (`None`), or hands
    /// `acquire` back. KMS can wait on an acquire point's fence, but not on a point
    /// no fence was submitted for.
    fn latch_with(&mut self, index: usize, acquire: Acquire) -> Option<Acquire> {
        let unsubmitted = matches!(acquire, Acquire::Unsubmitted(_));

        if unsubmitted || !self.in_view_of(index, |state| state.latch_for_scanout(index)) {
            return Some(acquire);
        }

        // A pending fence queues the commit instead: KMS would wait for it with no
        // timeout, and a stuck fence stalls the plane.
        // opt-switch: owner=lead since=2026-12-16
        let gpu_fence = stilra_sys::opt!("gpu-implicit-fence");

        if gpu_fence && self.latch_fence_pending(index, &acquire) {
            stilra_sys::opt_active!("gpu-implicit-fence");
            return Some(acquire);
        }

        let shown = acquire
            .wait(FenceWaiter::Reader, &self.sync.poll)
            .ok()
            .flatten()
            .map_or(ShownAcquire::Implicit, |explicit| explicit.shown);

        self.surfaces[index].show_acquire(shown);

        None
    }

    /// A dma-buf bound for a KMS plane (primary or overlay) latches at once: KMS waits on
    /// its acquire fence (`IN_FENCE_FD`, `Scanout::show`) instead of the compositor, and
    /// GPU dma-bufs skip the Vulkan copier while on the plane. Composed buffers keep the
    /// CPU wait until the renderer can wait on fences. With explicit sync
    /// (`linux-drm-syncobj-v1`) KMS waits on the acquire point's fence instead.
    ///
    /// A CPU-readable buffer qualifies only on a mapped surface already on a plane: one
    /// that ends up composed waits for its fence when its pixels are read. A GPU buffer
    /// may also map a surface: if composition needs it, the Vulkan import waits for the
    /// fence on the device (`State::import_lease`).
    fn latch_for_scanout(&mut self, index: usize) -> bool {
        let surface = &self.surfaces[index];
        let image = surface
            .staged
            .buffer
            .as_set()
            .and_then(|buffer| buffer.data::<Image>());

        let latch = image.is_some_and(|image| surface.mapped || image.map.is_none())
            && self.direct.scanout.is_some()
            && surface.dma.queue.is_empty()
            && !surface.dma.restoring
            && surface.next_color() == *surface.current_color()
            && self.retain_candidate(index);

        if latch {
            let id = surface.id.into();
            self.trace
                .push(crate::trace::Event::Number("dmabuf-scanout-latch", id));
        }

        latch
    }
}

impl Pending {
    /// Last color change waiting to apply before the next commit.
    pub(crate) fn queued_color(
        &self,
    ) -> Option<wm_buffer::staged::Update<stilra_color::ColorDescription>> {
        self.queue
            .iter()
            .rev()
            .find(|commit| !commit.color.description.is_preserved())
            .map(|commit| commit.color.description)
    }

    /// Frees the kept readback host buffer; the next readback allocates it again.
    pub(crate) fn drop_spare(&mut self) {
        self.spare = None;
    }

    pub(crate) fn leave_copy_path(&mut self) {
        self.spare = None;
        self.replace_placeholder(false);
        self.retain_pixels = false;
    }

    pub(super) fn queue_empty(&self) -> bool {
        self.queue.is_empty()
    }

    /// The off-loop copy of the newest deferred commit, if it has one.
    pub(crate) fn tail_copy(&self) -> Option<&wm_buffer::shm::copies::Ticket> {
        self.queue
            .back()
            .and_then(|commit| commit.shm_copy.as_ref())
    }

    /// Deferred commits waiting here (commit-path verify digest).
    pub(crate) fn queue_len(&self) -> usize {
        self.queue.len()
    }

    pub(crate) fn holds(&self, buffer: &WlBuffer) -> bool {
        self.current.as_ref() == Some(buffer)
            || self
                .queue
                .iter()
                .any(|commit| commit.buffer.as_set() == Some(buffer))
    }
}

impl crate::state::Surface {
    pub(crate) fn retire_dma(
        &mut self,
        releases: &mut super::Release,
        trace: &mut crate::trace::Trace,
    ) {
        let id = self.id;
        let dma = &mut self.dma;
        dma.cancel_recovery();
        // A lease import still reads the current buffer: release it once the copy ends.
        let restoring = std::mem::take(&mut dma.restoring).then(|| dma.active_copy.take());

        match (restoring.flatten(), dma.current.take()) {
            (Some(copy), Some(buffer)) => releases.orphans.push((copy, buffer)),
            (_, buffer) => releases.retire(buffer),
        }

        for mut commit in dma.queue.drain(..) {
            if let Some(tree) = &commit.tree {
                tree.retire(&self.obj);
            }
            crate::render::presentation::discard(&mut commit.presentation, id, trace);
            let buffer = commit.buffer.into_set();

            // Only the queue head can own an in-flight host destination.
            if let (Some(copy), Some(buffer)) = (dma.active_copy.take(), buffer.as_ref()) {
                trace.push(crate::trace::Event::Number(
                    "dmabuf-copy-retired",
                    id.into(),
                ));
                releases.orphans.push((copy, buffer.clone()));
            } else if commit.shm_lease.is_none() {
                // A dropped shm lease releases its buffer once no frame holds it.
                releases.retire(buffer);
            }
        }
    }
}

/// Whether the pixels behind a plane lease stay: the surface and its image are unchanged.
fn retains_pixels(
    surface: &crate::state::Surface,
    gpu: &Option<crate::gpu::Renderer>,
    size: (i32, i32),
) -> bool {
    surface.mapped
        && !surface.dma.placeholder()
        && surface.held.is_none()
        && surface.next_color() == *surface.current_color()
        && !crate::gpu::dmabuf::samples_current(gpu, surface)
        && surface.damage.is_empty()
        && (surface.image.w, surface.image.h) == size
        && surface.staged.buffer.as_set() == surface.dma.current.as_ref()
}

/// Whether the surface's timing holds the commit back (or a subsurface tree does), and
/// whether the commit is plain: no tree, no timing wait.
fn timing_state(surface: &crate::state::Surface, tree: bool) -> (bool, bool) {
    let timing = surface.frames.timing.constraint(surface.sub.is_some());
    let blocked = tree
        || timing
            .deadline(&surface.frames.timing, surface.rect.is_some())
            .is_some();

    (blocked, !tree && !timing.wait && timing.at.is_none())
}
