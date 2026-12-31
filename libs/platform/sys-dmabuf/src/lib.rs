//! Rarely used stilra-sys modules for dmabuf and shared-memory import: udmabuf, the shm pool and the import routing.
#![expect(
    unsafe_code,
    reason = "This crate owns the safe wrappers for system interfaces."
)]

pub mod dmabuf;
pub mod fence_info;
pub mod pool;
pub mod shm_dmabuf;
pub mod shm_route;
