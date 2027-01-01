mod start;
pub(crate) mod targets;
use crate::render::gpu::dmabuf::ImportsStale as _;
use crate::render::gpu::shm_holds::GpuShmHoldsNearRenderer;
use crate::render::gpu::targets::GpuTargetState;
use overview::OverviewLayers as _;
use propagation::PropagationTrack as _;
pub use start::initial_frame;
pub(crate) use start::{device, watch_or_restore};
pub(crate) mod audit;
mod banner;
pub(crate) mod callbacks;
#[cfg(feature = "unit-tests")]
pub(crate) use callbacks::test_client;
pub(crate) mod capture;
pub(crate) use capture::CAPTURE;
mod color;
mod compose;
mod cursor;
pub(crate) mod damage;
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
use wm_gpu::{coalesce, profile_jobs, profile_probe, shm_import};

pub use options::Selection;

#[cfg(feature = "testing")]
pub(crate) use options::LAVAPIPE_NOTICE;
#[cfg(feature = "testing")]
pub(crate) use options::lavapipe_noticed;
use std::io::Result;
use stilra_sys::event::Poll;

pub use wm_gpu::COMPLETE;

/// The root's renderer: the Vulkan renderer proper (`wm_gpu::Renderer`) and
/// what painting `State`'s scene keeps between frames.
pub struct Renderer {
    /// Boxed: the renderer moves in and out of `State` several times a frame.
    pub core: Box<wm_gpu::Renderer<stilra_sys_vulkan::vk::Canvas>>,
    propagation: propagation::Propagation,
    retention: retention::Retention,
    caches: effects::BlurCaches,
    overview: overview::Overview,
    imports: dmabuf::Imports,
    /// Client buffers held for a GPU copy, and their imports.
    shm_holds: shm_holds::Holds,
    native: hdr::NativeImages,
    cursor: cursor::Sprite,
    banner: banner::Texture,
    color: color::Textures,
    /// Whether the last frame on the active view used the unified 10-bpc HDR scene.
    hdr_scene: bool,
}

impl Renderer {
    pub(crate) fn new(core: wm_gpu::Renderer<stilra_sys_vulkan::vk::Canvas>) -> Self {
        Self {
            core: Box::new(core),
            propagation: propagation::Propagation::default(),
            retention: retention::Retention::default(),
            caches: effects::BlurCaches::default(),
            overview: overview::Overview::default(),
            imports: dmabuf::Imports::default(),
            shm_holds: shm_holds::Holds::default(),
            native: hdr::NativeImages::default(),
            cursor: cursor::Sprite::default(),
            banner: banner::Texture::default(),
            color: color::Textures::default(),
            hdr_scene: false,
        }
    }

    /// Syncs unified HDR mode transitions, plans HDR paths, propagates backdrop
    /// damage, and coalesces output damage before drawing a frame.
    pub(super) fn prepare_frame(&mut self, state: &mut State) {
        if hdr_scene::sync_mode(&mut self.hdr_scene, state) {
            self.caches.clear();
            self.overview.forget();
        }

        crate::render::hdr_surface::plan(state, Some(self));
        self.propagation.apply(state, &mut self.caches);
        self.merge_dirty(state);
    }

    pub fn forget(&mut self, id: u32) {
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
