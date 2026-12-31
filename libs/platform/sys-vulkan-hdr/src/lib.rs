//! The output side of a frame: HDR scene and light passes, PQ encoding, SDR tuning,
//! display overlays, readback, mirroring and submission.

#![expect(
    unsafe_code,
    reason = "This crate owns the safe wrappers for the Vulkan API."
)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

use canvas::{Canvas, Paint};
use stilra_sys_vulkan_api::vk::Area;
use stilra_sys_vulkan_device::Format;
use stilra_sys_vulkan_effects::{blur, shadow};
use stilra_sys_vulkan_ffi::{constants, ffi};
use stilra_sys_vulkan_frame::{canvas, output_stage, pq_state, upload};
use stilra_sys_vulkan_memory::{staging, texture, upload_region};
use stilra_sys_vulkan_pipelines::{hdr_pipelines, hdr_scene_pipelines, pipelines, shaders};
use stilra_sys_vulkan_resources::{layers, target};
use upload::Uploads;
pub mod capture_patch;
pub mod display_codes;
pub mod display_overlay;
pub mod hdr_capture;
pub mod hdr_scene;
pub mod light;
pub mod mirror_record;
pub mod output_encode;
pub mod pq_copy;
pub mod readback;
pub mod sdr;
pub mod shm_probe;
pub mod submit;

/// Extension traits carrying the canvas methods of this crate.
pub mod prelude {
    pub use crate::capture_patch::{CanvasCapturePatch, UploadsCapturePatch};
    pub use crate::display_codes::{CanvasDisplayCodes, PaintDisplayCodes};
    pub use crate::display_overlay::PaintDisplayOverlay;
    pub use crate::hdr_capture::CanvasHdrCapture;
    pub use crate::hdr_scene::encode::{CanvasEncode, PaintEncode};
    pub use crate::hdr_scene::{CanvasHdrScene, PaintHdrScene, UploadsHdrScene};
    pub use crate::light::PaintLight;
    pub use crate::mirror_record::{CanvasMirrorRecord, UploadsMirrorRecord};
    pub use crate::output_encode::CanvasOutputEncode;
    pub use crate::pq_copy::{CanvasPqCopy, UploadsPqCopy};
    pub use crate::readback::dump::CanvasDump;
    pub use crate::readback::{CanvasReadback, UploadsReadback};
    pub use crate::sdr::{CanvasSdr, UploadsSdr};
    pub use crate::shm_probe::CanvasShmProbe;
    pub use crate::submit::{CanvasSubmit, PaintSubmit};
    pub use stilra_sys_vulkan_commit::prelude::*;
    pub use stilra_sys_vulkan_effects::prelude::*;
}

#[cfg(test)]
mod test_hooks;

/// The names unit tests share.
#[cfg(test)]
mod vk {
    pub use crate::display_codes::Shown;
    pub use crate::hdr_capture;
    pub use crate::readback::{self, CapturePlanes};
    pub(crate) use crate::test_hooks;
    pub use stilra_sys_vulkan_device::{Device, Format};
    pub use stilra_sys_vulkan_frame::canvas::Area;
    pub use stilra_sys_vulkan_frame::canvas::{self, Canvas};
    pub use stilra_sys_vulkan_pipelines::QuadPipelines;
}

/// Tests of `frame` state that record through the passes above it.
#[cfg(test)]
mod tests {
    mod host_pixels;
    mod quad;
    mod screen;
}
