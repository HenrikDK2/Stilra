pub(crate) mod start;
pub(crate) use crate::commit::dmabuf::sampled::device;
pub use start::initial_frame;
#[cfg(feature = "unit-tests")]
use wm_gpu_paint::backdrop_rules;
pub(crate) mod callbacks;
#[cfg(feature = "unit-tests")]
pub(crate) use callbacks::test_client;
pub(crate) use wm_render::gpu_capture::CAPTURE;
mod compose;
use wm_gpu_scene::cursor;
pub(crate) mod dmabuf;
pub(crate) mod dumb;
pub(crate) mod dump;
mod effects;
#[cfg(feature = "testing")]
pub(crate) use wm_gpu_scene::emulated;
pub(crate) mod fallback;
pub(crate) mod frame_loop;
pub use frame_loop::GpuModState;
pub(crate) mod frame_plan;
mod ghost;
use wm_gpu_scene::hdr;
mod hdr_direct;
pub(crate) mod hdr_scene;
mod hdr_submit;
pub(crate) mod kms;
pub(crate) mod lazy;
pub mod lost;
mod occlusion;
pub(crate) mod offscreen;
pub(crate) mod options;
use wm_gpu_scene::overview;
pub(crate) mod pinned;
pub(crate) mod propagation;
pub(crate) mod retention;
mod scene;
pub(crate) mod shm_holds;
#[cfg(feature = "unit-tests")]
pub(crate) mod test_vulkan;
mod underlay;
pub(crate) mod view;
pub(crate) use retention::snapshot::HIDDEN_SNAPSHOT;
pub(crate) use shm_holds::TOKEN as SHM_HOLD;
pub(crate) use wm_gpu::staging::STAGING_IDLE;

pub use options::Selection;

#[cfg(feature = "testing")]
pub(crate) use options::LAVAPIPE_NOTICE;
#[cfg(feature = "testing")]
pub(crate) use options::lavapipe_noticed;

pub use wm_gpu::COMPLETE;

pub use wm_state::GpuRenderer as Renderer;
