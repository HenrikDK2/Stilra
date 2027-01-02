//! What the renderer settles before it draws a frame.
use wm_commit_intake::sampled::import::ImportsMark as _;
use wm_commit_pixels::shm::holds::GpuShmHoldsNearRenderer as _;
use wm_compose::gpu_targets::GpuTargetState as _;
use wm_compose::propagation::PropagationTrack as _;
use wm_gpu::coalesce;
use wm_gpu_scene::hdr_scene;
use wm_gpu_scene::overview::OverviewLayers as _;
use wm_gpu_scene::scene;
use wm_render::gpu_capture as capture;
use wm_state::GpuRenderer as Renderer;
use wm_state::State;

/// Frame planning of the renderer over `State`.
pub trait GpuFramePlan {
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

        wm_hdr::paths::plan(state, Some(self));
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
