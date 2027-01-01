//! Where the renderer and the compositor state reach the holds of `wm-gpu-model`.
use crate::commit::shm_restore::ShmRestoreStateOps as _;
use crate::render::gpu::Renderer;
use crate::render::gpu::lazy::GpuLazyRenderer;
use crate::render::gpu::shm_import::ShmImport;
use crate::state::State;
use crate::window_management::arrange::configure::ArrangeConfigureState as _;
use stilra_sys::event::Poll;
use stilra_sys::time::monotonic_ns;
use stilra_sys_dmabuf::shm_route::Cause;
use wayland_server::backend::ObjectId;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wm_commit_model::direct::DirectPresent;
use wm_core::layout::Rect;
use wm_gpu_model::holds::{Expired, Held};
pub(crate) use wm_gpu_model::holds::{Holds, Miss, TOKEN};

/// Gpu shm holds behaviour of the renderer.
pub(crate) trait GpuShmHoldsRenderer {
    /// Holds `attachment` for a GPU copy of `damage` into texture `id` in the next
    /// frame. False when the buffer copies on the CPU.
    fn hold_shm(
        &mut self,
        id: u32,
        attachment: &DirectPresent,
        damage: Vec<Rect>,
        bounds: Rect,
        poll: &Poll,
    ) -> bool;
    /// Whether shm buffers are imported at all. False leaves every commit on the
    /// copy path, untouched.
    fn copies_shm(&self) -> bool;
    /// Whether a commit of shm buffer `resource` would be held for a GPU copy.
    fn imports_shm(&mut self, resource: &WlBuffer) -> bool;
    /// Why the last hold or expectation of a commit answered no.
    fn shm_miss(&self) -> Option<Miss>;
    /// The step and errno behind the last `Miss::Refused` answer.
    fn shm_cause(&self) -> Cause;
    /// Copies texture `id`'s held damage on the CPU: a reader or a newer CPU commit
    /// needs it in staging.
    fn flush_shm_hold(&mut self, id: u32) -> std::io::Result<()>;
    /// Whether texture `id` currently holds a client SHM buffer for a GPU copy.
    fn holds_shm(&self, id: u32) -> bool;
}

impl GpuShmHoldsRenderer for Renderer {
    fn hold_shm(
        &mut self,
        id: u32,
        attachment: &DirectPresent,
        damage: Vec<Rect>,
        bounds: Rect,
        poll: &Poll,
    ) -> bool {
        // A directly presented frame reads no textures.
        if self.core.direct || !self.copies_shm() {
            self.shm_holds.refuse(Miss::Direct);

            return false;
        }

        // No hold without the timer that bounds its wait.
        if !self.shm_holds.register_timer(poll) {
            self.shm_holds.refuse(Miss::Direct);

            return false;
        }

        let Some(source) = self.shm_holds.source(
            &self.core.shm_import,
            &self.core.canvas,
            attachment.buffer(),
            monotonic_ns(),
        ) else {
            return false;
        };

        let held = Held::new(attachment.clone(), source);

        self.shm_holds
            .hold(id, held, damage, bounds, monotonic_ns());
        self.shm_holds.sync_timer();

        true
    }

    #[inline]
    fn copies_shm(&self) -> bool {
        matches!(self.core.shm_import, ShmImport::Udmabuf(_))
    }

    fn imports_shm(&mut self, resource: &WlBuffer) -> bool {
        if self.core.direct || !self.copies_shm() {
            self.shm_holds.refuse(Miss::Direct);

            return false;
        }

        self.shm_holds.expects(resource, monotonic_ns())
    }

    #[inline]
    fn shm_miss(&self) -> Option<Miss> {
        self.shm_holds.miss()
    }

    #[inline]
    fn shm_cause(&self) -> Cause {
        self.shm_holds.cause()
    }

    fn flush_shm_hold(&mut self, id: u32) -> std::io::Result<()> {
        // Every CPU commit and reader asks; most surfaces hold nothing.
        if !self.shm_holds.holds(id) {
            return Ok(());
        }

        let result = self.shm_holds.flush(&mut self.core.canvas, id);
        self.shm_holds.sync_timer();
        result
    }

    #[inline]
    fn holds_shm(&self, id: u32) -> bool {
        self.shm_holds.holds(id)
    }
}

/// Gpu shm holds behaviour of the renderer.
pub(in crate::render::gpu) trait GpuShmHoldsNearRenderer {
    /// Texture `id` is replaced or gone: its held buffer is released uncopied.
    fn drop_shm_hold(&mut self, id: u32);
}

impl GpuShmHoldsNearRenderer for Renderer {
    #[inline]
    fn drop_shm_hold(&mut self, id: u32) {
        self.shm_holds.drop_hold(id);
    }
}

/// Gpu shm holds behaviour of the compositor.
pub(crate) trait GpuShmHoldsState {
    /// A shm `wl_buffer` was destroyed.
    fn forget_shm_import(&mut self, buffer: &ObjectId);
    /// The deadline timer fired: holds no frame copied go to the CPU copy.
    /// Returns whether any hold expired.
    fn expire_shm_holds(&mut self) -> bool;
}

impl GpuShmHoldsState for State {
    fn forget_shm_import(&mut self, buffer: &ObjectId) {
        if let Some(gpu) = &mut self.render.gpu {
            gpu.shm_holds.forget_buffer(&mut gpu.core.canvas, buffer);
            gpu.shm_holds.sync_timer();
        }
    }

    fn expire_shm_holds(&mut self) -> bool {
        let Some(gpu) = &mut self.render.gpu else {
            return false;
        };

        gpu.shm_holds.timer_fired();

        let (flushed, any_expired) = gpu.shm_holds.expire(&mut gpu.core.canvas, monotonic_ns());

        gpu.shm_holds.sync_timer();

        self.finish_expired_shm_holds(flushed);
        any_expired
    }
}

/// Gpu shm holds behaviour of the compositor.
pub(in crate::render::gpu) trait GpuShmHoldsNearState {
    /// The buffers a recorded frame copies from stay held until it completes.
    fn retire_shm_copies(&mut self, gpu: &mut Renderer);
}

impl GpuShmHoldsNearState for State {
    fn retire_shm_copies(&mut self, gpu: &mut Renderer) {
        for attachment in gpu.shm_holds.take_copied() {
            self.sync.release.retire_shm(attachment);
        }

        gpu.shm_holds.sync_timer();
    }
}

/// Gpu shm holds behaviour of the compositor.
trait GpuShmHoldsOwnState {
    fn finish_expired_shm_holds(&mut self, flushed: Vec<Expired>);
}

impl GpuShmHoldsOwnState for State {
    fn finish_expired_shm_holds(&mut self, flushed: Vec<Expired>) {
        let mut lookups = crate::state::IdLookups::default();
        let mut repaint = false;
        for hold in flushed {
            let (id, incompatible) = match hold {
                Expired::Staged(id) => (id, None),
                Expired::Incompatible(id, attachment) => (id, Some(attachment)),
            };
            let Some(index) = lookups.find(&self.surfaces, id) else {
                continue;
            };

            if let Some(_attachment) = incompatible {
                if let Some(gpu) = &mut self.render.gpu {
                    gpu.release_commits(id);
                    gpu.forget(id);
                }

                let part = &mut self.surfaces[index];
                let pending = std::mem::replace(
                    &mut part.damage,
                    crate::render::Damage::new(part.image.w, part.image.h),
                );
                repaint |= self.restore_missing_lazy_pixels(index);
                self.surfaces[index].damage = pending;
            }

            if let Some(rect) = self.surfaces[index].rect {
                self.dirty.add(rect);
            }
        }

        if repaint {
            self.flush_configures();
        }
    }
}

/// Evicts idle and off-workspace udmabuf pins and returns the remaining wait until the next
/// non-pending pin expires, if any.
pub(super) fn purge_idle(holds: &mut Holds, state: &State, now: u64) -> Option<u64> {
    holds.purge_idle(now, || shown_surfaces(state))
}

/// Earliest monotonic deadline when a non-pending pinned SHM import can be evicted.
pub(super) fn next_idle_deadline(holds: &Holds, state: &State) -> Option<u64> {
    holds.next_idle_deadline(|| shown_surfaces(state))
}

/// The surfaces on screen, ascending: what `Holds` keeps imports for the longest.
fn shown_surfaces(state: &State) -> Vec<u32> {
    let mut ids: Vec<u32> = state
        .surfaces
        .iter()
        .filter(|surface| crate::render::gpu::retention::surface_shown(state, surface))
        .map(|surface| surface.id)
        .collect();
    ids.sort_unstable();
    ids
}
