//! Gauges `profiler.json` carries beside the resource sampler: VRAM per phase, scanout image
//! counts, shm-route failures, the CPU sampler and peak memory per client type. Live sources
//! only count; the formatting and the fixture tests live here.

pub use wm_profile_memory::clients;
pub mod cpu_sampler;
pub use wm_profile_report_api::scanout;
pub mod shm_routes;
pub mod vram;
