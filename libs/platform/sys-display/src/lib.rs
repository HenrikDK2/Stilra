//! Display and input device access: DRM/KMS, device discovery and VT sessions, evdev.
//!
//! Split from `stilra-sys` so crates that never touch display hardware build without it.
#![expect(
    unsafe_code,
    reason = "This crate owns the safe wrappers for the display and input device interfaces."
)]

pub mod device;
pub mod drm;
pub mod evdev;
