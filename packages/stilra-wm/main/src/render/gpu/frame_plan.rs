//! What the renderer settles before it draws a frame.
use super::{hdr_scene, scene};
use crate::commit::dmabuf::sampled::import::ImportsMark as _;
use crate::commit::shm::holds::GpuShmHoldsNearRenderer as _;
use crate::render::gpu::overview::OverviewLayers as _;
use crate::render::gpu::propagation::PropagationTrack as _;
use crate::render::gpu::targets::GpuTargetState as _;
use crate::state::State;
use wm_gpu::coalesce;
use wm_render::gpu_capture as capture;
use wm_state::GpuRenderer as Renderer;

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
