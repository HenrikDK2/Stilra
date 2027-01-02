pub(crate) use crate::commit::dmabuf::sampled::device;
pub(crate) use wm_gpu_frame::start;
#[cfg(feature = "unit-tests")]
use wm_gpu_paint::backdrop_rules;
pub(crate) mod callbacks;
#[cfg(feature = "unit-tests")]
pub(crate) use callbacks::test_client;
#[cfg(feature = "unit-tests")]
use wm_gpu_frame::compose;
#[cfg(feature = "unit-tests")]
use wm_gpu_scene::cursor;
pub(crate) use wm_render::gpu_capture::CAPTURE;
pub(crate) mod dmabuf;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_gpu_frame::dumb;
pub(crate) use wm_gpu_frame::dump;
mod effects;
#[cfg(feature = "testing")]
pub(crate) use wm_gpu_scene::emulated;
pub(crate) mod fallback;
pub(crate) use wm_gpu_frame::frame_loop;
pub(crate) use wm_gpu_frame::frame_plan;
mod ghost;
#[cfg(feature = "unit-tests")]
use wm_gpu_scene::hdr;
mod hdr_direct;
pub(crate) mod hdr_scene;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_gpu_frame::kms;
pub(crate) mod lazy;
pub mod lost;
mod occlusion;
#[cfg(feature = "unit-tests")]
use wm_gpu_scene::overview;
pub(crate) mod pinned;
pub(crate) mod propagation;
pub(crate) mod retention;
mod scene;
pub(crate) use wm_gpu_frame::shm_holds;
pub(crate) use wm_gpu_frame::staging;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_testbed::vulkan as test_vulkan;
pub(crate) mod view;
pub(crate) use retention::snapshot::HIDDEN_SNAPSHOT;
pub(crate) use wm_gpu::staging::STAGING_IDLE;

pub use wm_gpu::COMPLETE;
pub use wm_gpu::options::Selection;

#[cfg(feature = "unit-tests")]
pub use wm_state::GpuRenderer as Renderer;
