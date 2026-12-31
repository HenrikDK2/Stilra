//! Plane assignment and scanout: the device-free per-frame planner ([`planes`]) and the
//! plane caps, atomic plane requests and TEST_ONLY validation ([`scanout`]).

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod planes;
pub mod scanout;
