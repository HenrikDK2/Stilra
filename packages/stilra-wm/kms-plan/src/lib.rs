//! Connector, mode and CRTC discovery into a [`plan::Plan`] (HDR signalling, VRR, rotation,
//! gamma/CTM encoding, dry-run reports) and the SDR output transform it shares ([`sdr`]).

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod plan;
pub mod sdr;

use wm_kms_heads::{heads, persist};
use wm_kms_scanout::scanout;
use wm_kms_timing::timing;

pub use plan::{Options, Plan};
