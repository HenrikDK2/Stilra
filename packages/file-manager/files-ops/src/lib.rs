//! File manager worker requests and filesystem reads.

pub mod apps;
pub mod archiver;
mod archiver_progress;
pub mod compress;
pub mod devices;
mod extract_verify;
pub use fileops::extract;
pub mod fileops;
pub mod folder_size;
pub mod gvfs;
pub mod lanes;
pub mod launcher;
pub mod listing;
pub mod loader;
pub mod network;
pub mod places;
pub mod properties;
mod statvfs;
pub mod thumb;
