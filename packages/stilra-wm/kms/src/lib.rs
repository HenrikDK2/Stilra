//! KMS mechanics below `wm`. This crate keeps GPU scanout target bookkeeping
//! ([`gpu_target`]), the CRTC color tables ([`sdr_lut`]) and the process that keeps the
//! display between two sessions ([`keeper`]), and re-exports the layers below it:
//! planning (`wm-kms-plan`), monitor heads and persisted state (`wm-kms-heads`), planes
//! and scanout (`wm-kms-scanout`), pacing (`wm-kms-timing`) and the shared report types
//! (`wm-kms-api`). No `wm` types and no `State`: the root's KMS session
//! (`wm::backend::kms::Session`) drives these with plain data and keeps the State glue
//! (frame submission, presentation callbacks, cursor, input devices, hotplug).

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod gpu_target;
pub mod keeper;
pub mod sdr_lut;

pub use wm_kms_api::{phase, report};
pub use wm_kms_heads::{heads, persist};
pub use wm_kms_plan::{plan, sdr};
pub use wm_kms_scanout::{planes, scanout};
pub use wm_kms_timing::{gpu_model, timing};

pub use plan::{Options, Plan};
