//! Scanout mechanics: plane caps into a [`crate::planes::PlaneModel`], atomic plane
//! requests, the device side (real card or `--kms-fake`) and plane discovery.
pub mod caps;
pub mod device;
pub mod request;
pub mod retry;
pub mod setup;

pub use device::{CardDevice, Device, FakeDevice, FbSource};
