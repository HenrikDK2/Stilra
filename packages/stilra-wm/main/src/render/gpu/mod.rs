pub(crate) use crate::commit::dmabuf::sampled::device;
pub(crate) use wm_gpu_frame::start;
pub(crate) mod callbacks;
pub(crate) use wm_render::gpu_capture::CAPTURE;
pub(crate) mod dmabuf;
pub(crate) use wm_gpu_frame::dump;
mod effects;
#[cfg(feature = "testing")]
pub(crate) use wm_gpu_scene::emulated;
pub(crate) mod fallback;
pub(crate) use wm_gpu_frame::frame_loop;
pub(crate) use wm_gpu_frame::frame_plan;
mod ghost;
mod hdr_direct;
pub(crate) mod hdr_scene;
pub(crate) mod lazy;
pub mod lost;
mod occlusion;
pub(crate) mod pinned;
pub(crate) mod propagation;
pub(crate) mod retention;
mod scene;
pub(crate) use wm_gpu_frame::shm_holds;
pub(crate) use wm_gpu_frame::staging;
pub(crate) mod view;
pub(crate) use retention::snapshot::HIDDEN_SNAPSHOT;
pub(crate) use wm_gpu::staging::STAGING_IDLE;

pub use wm_gpu::COMPLETE;
pub use wm_gpu::options::Selection;

pub use wm_state::GpuRenderer as Renderer;
