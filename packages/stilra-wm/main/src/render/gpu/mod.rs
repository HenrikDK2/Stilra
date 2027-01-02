pub(crate) use crate::commit::dmabuf::sampled::device;
#[cfg(feature = "testing")]
pub(crate) use wm_gpu_frame::dump;
pub(crate) use wm_gpu_frame::frame_loop;
pub(crate) use wm_gpu_frame::start;
#[cfg(feature = "testing")]
pub(crate) use wm_gpu_scene::emulated;
pub(crate) use wm_render::gpu_capture::CAPTURE;
pub mod lost;
pub(crate) mod retention;
pub(crate) use retention::snapshot::HIDDEN_SNAPSHOT;
pub(crate) use wm_gpu::staging::STAGING_IDLE;
pub(crate) use wm_gpu_frame::shm_holds;
pub(crate) use wm_gpu_frame::staging;

pub use wm_gpu::COMPLETE;
pub use wm_gpu::options::Selection;
