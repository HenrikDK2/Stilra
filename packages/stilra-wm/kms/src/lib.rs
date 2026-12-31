//! KMS mechanics below `wm`: connector, mode and CRTC discovery into a [`plan::Plan`]
//! (HDR signalling, VRR, rotation, gamma/CTM encoding, dry-run reports), the device-free
//! plane planner ([`planes`]), plane caps and atomic plane requests with TEST_ONLY
//! validation ([`scanout`]), GPU scanout target bookkeeping ([`gpu_target`]), vblank
//! pacing ([`timing`], [`gpu_model`], from `wm-kms-timing`), the per-monitor state file
//! ([`persist`]) and the process that keeps the display between two sessions
//! ([`keeper`]). No `wm` types and no
//! `State`: the root's KMS session (`wm::backend::kms::Session`) drives these with plain
//! data and keeps the State glue (frame submission, presentation callbacks, cursor,
//! input devices, hotplug).

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod gpu_target;
pub mod heads;
pub mod keeper;
pub mod persist;
pub use wm_kms_api::phase;
pub mod plan;
pub mod planes;
pub use wm_kms_api::report;
pub mod scanout;
pub mod sdr;
pub mod sdr_lut;
pub use wm_kms_timing::{gpu_model, timing};

pub use plan::{Options, Plan};
