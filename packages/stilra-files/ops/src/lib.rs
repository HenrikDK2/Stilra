//! File manager worker requests, coordinator lanes, listing, properties, and facade re-exports.

#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )
)]

pub mod apps;
pub mod lanes;
pub mod listing;
pub mod loader;
pub mod places;
pub mod properties;

pub use files_archiver::{archiver, compress};
pub use files_devices as devices;
pub use files_fileops as fileops;
pub use files_fileops::extract;
pub use files_folder_size as folder_size;
pub use files_network_ops::{gvfs, network};
pub use files_thumb::{launcher, thumb};
