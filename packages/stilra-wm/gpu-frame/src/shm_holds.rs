//! Where the renderer and the compositor state reach the holds of `wm-gpu-model`.
use crate::frame_plan::GpuFramePlan;
use stilra_sys::time::monotonic_ns;
use wm_commit_intake::configure::ArrangeConfigureState as _;
use wm_commit_pixels::lazy::renderer::GpuLazyRenderer;
use wm_commit_pixels::shm_restore::ShmRestoreStateOps as _;
use wm_gpu_model::holds::Expired;
pub use wm_gpu_model::holds::Holds;
use wm_state::GpuRenderer as Renderer;
use wm_state::State;

/// Gpu shm holds behaviour of the compositor.
pub trait GpuShmHoldsState {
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
pub trait GpuShmHoldsNearState {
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
        let mut lookups = wm_state::IdLookups::default();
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
                    wm_core_api::damage::Damage::new(part.image.w, part.image.h),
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
pub fn purge_idle(holds: &mut Holds, state: &State, now: u64) -> Option<u64> {
    holds.purge_idle(now, |ids| shown_surfaces(state, ids))
}

/// Earliest monotonic deadline when a non-pending pinned SHM import can be evicted.
pub fn next_idle_deadline(holds: &Holds, state: &State) -> Option<u64> {
    holds.next_idle_deadline(|ids| shown_surfaces(state, ids))
}

/// Fills `ids` with the surfaces on screen, ascending: what `Holds` keeps imports
/// for the longest.
pub fn shown_surfaces(state: &State, ids: &mut Vec<u32>) {
    let shown = state
        .surfaces
        .iter()
        .filter(|surface| wm_gpu_scene::retention::surface_shown(state, surface));
    ids.extend(shown.map(|surface| surface.id));
    ids.sort_unstable();
}
