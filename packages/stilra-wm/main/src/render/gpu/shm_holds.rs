//! Where the renderer and the compositor state reach the holds of `wm-gpu-model`.
use crate::commit::lazy::renderer::GpuLazyRenderer;
use crate::commit::shm_restore::ShmRestoreStateOps as _;
use crate::render::gpu::frame_plan::GpuFramePlan;
use crate::state::State;
use crate::window_management::arrange::configure::ArrangeConfigureState as _;
use stilra_sys::time::monotonic_ns;
use wm_gpu_model::holds::Expired;
pub(crate) use wm_gpu_model::holds::{Holds, TOKEN};
use wm_state::GpuRenderer as Renderer;

/// Gpu shm holds behaviour of the compositor.
pub(crate) trait GpuShmHoldsState {
    /// The deadline timer fired: holds no frame copied go to the CPU copy.
    /// Returns whether any hold expired.
    fn expire_shm_holds(&mut self) -> bool;
}

impl GpuShmHoldsState for State {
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
