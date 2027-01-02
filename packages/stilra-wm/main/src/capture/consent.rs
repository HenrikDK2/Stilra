//! Lives in `wm_capture_ops::consent`; its tests need the whole compositor.
#[cfg(feature = "unit-tests")]
pub(crate) use wm_capture_ops::consent::*;

#[cfg(feature = "unit-tests")]
use super::{
    StopReason,
    policy::{Grant, List, Origin, Verdict},
};
#[cfg(feature = "unit-tests")]
use crate::capture::{CaptureLifecycle as _, policy::CapturePolicy as _};
#[cfg(feature = "unit-tests")]
use crate::state::State;
#[cfg(feature = "unit-tests")]
use stilra_protocols::server::share::{wm_share_consent_v1::Answer, wm_share_v1::SourceKind};
#[cfg(feature = "unit-tests")]
use wayland_server::Client;

#[cfg(feature = "unit-tests")]
mod tests;
