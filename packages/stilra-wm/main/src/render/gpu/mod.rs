use crate::commit::dmabuf::sampled::import::ImportsMark;
mod start;
pub(crate) mod targets;
pub(crate) use crate::commit::dmabuf::sampled::device;
use crate::commit::shm::holds::GpuShmHoldsNearRenderer as _;
use crate::render::gpu::targets::GpuTargetState;
use overview::OverviewLayers as _;
use propagation::PropagationTrack as _;
pub use start::initial_frame;
pub(crate) use start::watch_or_restore;
pub(crate) mod audit;
use wm_gpu_paint::backdrop_rules;
use wm_gpu_paint::banner;
pub(crate) mod callbacks;
#[cfg(feature = "unit-tests")]
pub(crate) use callbacks::test_client;
pub(crate) mod capture;
pub(crate) use capture::CAPTURE;
use wm_gpu_paint::color;
mod compose;
mod cursor;
mod display;
pub(crate) mod dumb;
pub(crate) mod dump;
pub(crate) use wm_gpu::dumb::DumbTarget;
pub(crate) mod dmabuf;
mod effects;
#[cfg(feature = "testing")]
pub(crate) mod emulated;
pub(crate) mod fallback;
mod frame_loop;
pub use frame_loop::GpuModState;
mod ghost;
mod hdr;
mod hdr_direct;
pub(crate) mod hdr_scene;
mod hdr_submit;
pub(crate) mod kms;
pub(crate) mod lazy;
pub mod lost;
mod occlusion;
pub(crate) mod offscreen;
pub(crate) mod options;
mod overview;
pub(crate) mod pinned;
pub(crate) mod propagation;
pub(crate) mod retention;
mod scene;
pub(crate) mod shm_holds;
#[cfg(feature = "unit-tests")]
pub(crate) mod test_vulkan;
mod underlay;
pub(crate) mod view;
use crate::state::State;
pub(crate) use shm_holds::TOKEN as SHM_HOLD;
pub(crate) const HIDDEN_SNAPSHOT: u64 = (1 << 57) + 22;
pub(crate) use wm_gpu::staging::STAGING_IDLE;
use wm_gpu::{coalesce, profile_jobs, profile_probe};

pub use options::Selection;

#[cfg(feature = "testing")]
pub(crate) use options::LAVAPIPE_NOTICE;
#[cfg(feature = "testing")]
pub(crate) use options::lavapipe_noticed;
use std::io::Result;
use stilra_sys::event::Poll;

pub use wm_gpu::COMPLETE;

pub use wm_state::GpuRenderer as Renderer;

/// Frame planning of the renderer over `State`.
pub(crate) trait GpuFramePlan {
    /// Syncs unified HDR mode transitions, plans HDR paths, propagates backdrop
    /// damage, and coalesces output damage before drawing a frame.
    fn prepare_frame(&mut self, state: &mut State);
    fn forget(&mut self, id: u32);
    /// Replaces the output damage with fewer, larger rects: the frame then
    /// records a few draws per surface instead of a few per damaged line.
    /// Grown damage repaints unchanged pixels identically, and effects
    /// refilter stale cells under it before painting.
    fn merge_dirty(&mut self, state: &mut State);
}

impl GpuFramePlan for Renderer {
    /// Syncs unified HDR mode transitions, plans HDR paths, propagates backdrop
    /// damage, and coalesces output damage before drawing a frame.
    fn prepare_frame(&mut self, state: &mut State) {
        if hdr_scene::sync_mode(&mut self.hdr_scene, state) {
            self.caches.clear();
            self.overview.forget();
        }

        crate::render::hdr_surface::plan(state, Some(self));
        self.propagation.apply(state, &mut self.caches);
        self.merge_dirty(state);
    }

    fn forget(&mut self, id: u32) {
        self.propagation.forget(id);
        self.core.damage.remove(&id);
        self.drop_shm_hold(id);
        self.core.canvas.discard_texture(id);
        self.imports.forget(id);
    }

    /// Replaces the output damage with fewer, larger rects: the frame then
    /// records a few draws per surface instead of a few per damaged line.
    /// Grown damage repaints unchanged pixels identically, and effects
    /// refilter stale cells under it before painting.
    fn merge_dirty(&mut self, state: &mut State) {
        let _damage = stilra_trace::profile::span!("damage");
        capture::record(&mut self.core.capture, state);
        self.overview.plan(state, &self.core.canvas);
        scene::erase_indicator(state);
        state.gpu_repair_damage();
        coalesce::paint(&state.dirty, &mut self.core.merged);
        state.dirty.clear();

        for &rect in &self.core.merged {
            state.dirty.add(rect);
        }
    }
}
