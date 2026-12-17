//! Rarely used stilra-sys modules for network and file-system metadata: netlink, dial, socket helpers, xattr and zstd.
#![expect(
    unsafe_code,
    reason = "This crate owns the safe wrappers for system interfaces."
)]

pub mod dial;
pub mod netlink;
pub mod socket;
pub mod xattr;
pub mod zstd;
