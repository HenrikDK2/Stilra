//! A dma-buf commit's acquire fence: defer the commit until the client's GPU is done, or
//! latch it for a KMS plane, which waits on the fence itself.

use wayland_server::Resource;
use wm_buffer::dmabuf::Image;
use wm_commit::color::ColorSurfaceOps as _;
use wm_commit_dmabuf::commit::{enqueue_commit, snapshot_commit};
use wm_commit_dmabuf::release::Release;
use wm_commit_intake::sampled;
use wm_commit_pixels::scaled::kept_size;
use wm_commit_pixels::shm_copy::ShmCopyStateOps as _;
use wm_render::presentation::discard;
use wm_render::views::frame::ViewsFrameState as _;
use wm_state::{State, Surface};
use wm_trace_model::{Event, Trace};
use wm_window::fence::{
    DmabufFenceAcquireStateOps as _, delayed_acquire, fence_timeout, gate_passed, pending_acquire,
};
use wm_window::syncobj::acquire::SyncobjAcquireStateOps as _;
use wm_window::syncobj::{Acquire, FenceWaiter, ShownAcquire, SyncobjSurfaceOps as _};

/// Fenced GPU commits one client may keep queued across its surfaces.
pub const FENCED_PER_CLIENT: usize = 128;

/// `State` operations of this module.
pub trait DmabufFenceStateOps {
    /// Queues or latches surface `index`'s pending dma-buf commit. `false` when it applies
    /// now. `retain` is whether the buffer may stay on a plane for direct scanout.
    fn defer_dma_with(
        &mut self,
        index: usize,
        callbacks: Option<usize>,
        tree: Option<&std::rc::Rc<wm_commit_model::queue::Tree>>,
        retain: impl Fn(&State, usize) -> bool + Copy,
    ) -> bool;
}

impl DmabufFenceStateOps for State {
    #[inline]
    fn defer_dma_with(
        &mut self,
        index: usize,
        callbacks: Option<usize>,
        tree: Option<&std::rc::Rc<wm_commit_model::queue::Tree>>,
        retain: impl Fn(&State, usize) -> bool + Copy,
    ) -> bool {
        let Ok(acquire) = self.take_acquire(index) else {
            return true;
        };

        let surface = &mut self.surfaces[index];
        let (timing_blocked, plain) = timing_state(surface, tree.is_some());

        let acquire = if timing_blocked {
            acquire
        } else {
            let Some(acquire) = self.latch_with(index, acquire, retain) else {
                return false;
            };

            acquire
        };

        // A large shm commit copies off the event loop and waits here like a fence.
        let shm_copy = self.start_shm_copy(index, plain, retain);
        let surface = &mut self.surfaces[index];
        let image = surface
            .staged
            .buffer
            .as_set()
            .and_then(|buffer| buffer.data::<Image>());
        let sdr = !self.views.any_hdr(self.render.output_color.is_some());
        let gpu = &mut self.render.gpu;
        let gpu_image =
            image.filter(|image| image.map.is_none() && sampled::needs_copy(gpu, surface, sdr));
        let idle = !timing_blocked && surface.dma.queue.is_empty() && !surface.dma.restoring;

        // The commit waits for the acquire fence so the output submit never
        // waits on a client's unfinished GPU work.
        let (fence, shown) = pending_acquire(acquire, image, &self.sync.poll);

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
                        sampled::device(&self.render.gpu),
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
            let event = Event::Number("syncobj-wait", surface.id.into());
            self.trace.push(event);
        }

        let mut commit = snapshot_commit(surface, callbacks, fence, needs_copy, explicit);
        commit.fence_timeout = commit
            .fence
            .as_ref()
            .and_then(|_| fence_timeout(&self.sync.poll, &mut self.sync.fence_timer));
        commit.tree = tree.cloned();
        commit.shm_copy = shm_copy;
        commit.timing_blocked |= tree.is_some();
        enqueue_commit(commit, surface, &mut self.sync.scheduler);

        true
    }
}

trait DmabufFenceStateLocal {
    /// Latches the commit for a KMS plane with its acquire fence (`None`), or hands
    /// `acquire` back. KMS can wait on an acquire point's fence, but not on a point
    /// no fence was submitted for.
    fn latch_with(
        &mut self,
        index: usize,
        acquire: Acquire,
        retain: impl Fn(&State, usize) -> bool + Copy,
    ) -> Option<Acquire>;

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
    fn latch_for_scanout(&mut self, index: usize, retain: impl Fn(&State, usize) -> bool) -> bool;
}

impl DmabufFenceStateLocal for State {
    fn latch_with(
        &mut self,
        index: usize,
        acquire: Acquire,
        retain: impl Fn(&State, usize) -> bool + Copy,
    ) -> Option<Acquire> {
        let unsubmitted = matches!(acquire, Acquire::Unsubmitted(_));

        if unsubmitted || !self.in_view_of(index, |state| state.latch_for_scanout(index, retain)) {
            return Some(acquire);
        }

        // A pending fence queues the commit instead: KMS would wait for it with no
        // timeout, and a stuck fence stalls the plane.
        if self.latch_fence_pending(index, &acquire) {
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

    fn latch_for_scanout(&mut self, index: usize, retain: impl Fn(&State, usize) -> bool) -> bool {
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
            && retain(self, index);

        if latch {
            let id = surface.id.into();
            self.trace.push(Event::Number("dmabuf-scanout-latch", id));
        }

        latch
    }
}

/// `Surface` operations of this module.
pub trait DmabufFenceSurfaceOps {
    fn retire_dma(&mut self, releases: &mut Release, trace: &mut Trace);
}

impl DmabufFenceSurfaceOps for Surface {
    fn retire_dma(&mut self, releases: &mut Release, trace: &mut Trace) {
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

            discard(&mut commit.presentation, id, trace);
            let buffer = commit.buffer.into_set();

            // Only the queue head can own an in-flight host destination.
            if let (Some(copy), Some(buffer)) = (dma.active_copy.take(), buffer.as_ref()) {
                trace.push(Event::Number("dmabuf-copy-retired", id.into()));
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
    surface: &Surface,
    gpu: &Option<wm_state::GpuRenderer>,
    size: (i32, i32),
) -> bool {
    surface.mapped
        && !surface.dma.placeholder()
        && surface.held.is_none()
        && surface.next_color() == *surface.current_color()
        && !sampled::samples_current(gpu, surface)
        && surface.damage.is_empty()
        && (surface.image.w, surface.image.h) == size
        && surface.staged.buffer.as_set() == surface.dma.current.as_ref()
}

/// Whether the surface's timing holds the commit back (or a subsurface tree does), and
/// whether the commit is plain: no tree, no timing wait.
fn timing_state(surface: &Surface, tree: bool) -> (bool, bool) {
    let timing = surface.frames.timing.constraint(surface.sub.is_some());
    let blocked = tree
        || timing
            .deadline(&surface.frames.timing, surface.rect.is_some())
            .is_some();

    (blocked, !tree && !timing.wait && timing.at.is_none())
}
