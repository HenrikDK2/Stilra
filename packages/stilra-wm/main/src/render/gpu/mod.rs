pub(crate) mod start;
pub(crate) use crate::commit::dmabuf::sampled::device;
pub use start::initial_frame;
pub(crate) use wm_compose::gpu_audit as audit;
pub(crate) use wm_compose::gpu_targets as targets;
use wm_gpu_paint::backdrop_rules;
use wm_gpu_paint::banner;
pub(crate) use wm_gpu_paint::targets;
pub(crate) mod callbacks;
#[cfg(feature = "unit-tests")]
pub(crate) use callbacks::test_client;
pub(crate) use capture::CAPTURE;
use wm_gpu_paint::color;
pub(crate) use wm_render::gpu_capture as capture;
mod compose;
mod cursor;
use wm_gpu_paint::display;
pub(crate) mod dmabuf;
pub(crate) mod dumb;
pub(crate) mod dump;
mod effects;
#[cfg(feature = "testing")]
pub(crate) mod emulated;
pub(crate) mod fallback;
pub(crate) mod frame_loop;
pub use frame_loop::GpuModState;
pub(crate) mod frame_plan;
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
pub(crate) use retention::snapshot::HIDDEN_SNAPSHOT;
pub(crate) use shm_holds::TOKEN as SHM_HOLD;
use wm_gpu::coalesce;
pub(crate) use wm_gpu::staging::STAGING_IDLE;

pub use options::Selection;

#[cfg(feature = "testing")]
pub(crate) use options::LAVAPIPE_NOTICE;
#[cfg(feature = "testing")]
pub(crate) use options::lavapipe_noticed;

pub use wm_gpu::COMPLETE;

pub use wm_state::GpuRenderer as Renderer;
