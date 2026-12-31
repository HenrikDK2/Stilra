//! Entry points for this crate's allocation tests and microbenchmarks.

use super::per_plane::PerPlane;
use super::planes::PlaneFiles;
use super::{Format, ImageSize, Plane, planes};
use std::hint::black_box;
use std::io::Result;
use std::os::fd::BorrowedFd;

/// Builds the copy regions of one NV12 frame, as every dma-buf copy does.
pub fn copy_regions_nv12() -> usize {
    let size = ImageSize {
        width: black_box(1920),
        height: black_box(1080),
    };
    planes::copy_regions(black_box(Format::NV12), &size).len()
}

/// The CPU work one dma-buf copy does on its planes before recording: duplicate and check the
/// planes of an NV12 frame whose two planes share `file`, lay them out, take one duplicate per
/// backing store and one wait descriptor per store (duplicates stand in for exported sync_files,
/// which only a dma-buf can give).
pub fn plane_setup_nv12(file: BorrowedFd<'_>) -> Result<usize> {
    let size = ImageSize {
        width: black_box(1920),
        height: black_box(1080),
    };
    let planes = [
        Plane {
            fd: file,
            offset: 0,
            stride: 1920,
        },
        Plane {
            fd: file,
            offset: 1920 * 1080,
            stride: 1920,
        },
    ];
    let files = PlaneFiles::new(&planes)?;
    let layouts = files.layouts(&size, Format::NV12, &planes)?;
    let storage = files.storage_fds()?;
    let mut waits = PerPlane::default();
    for fence in storage.waits_with(true, |fd| fd.try_clone_to_owned()) {
        waits.push(fence?)?;
    }

    black_box(&layouts);
    Ok(waits.len())
}
