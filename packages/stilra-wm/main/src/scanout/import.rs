//! Client dma-bufs imported as KMS framebuffers, and their acquire fences.
use super::FbSource;
#[cfg(feature = "unit-tests")]
use super::request::Assignment;
#[cfg(feature = "unit-tests")]
use super::request::Prop;
#[cfg(feature = "unit-tests")]
use wm_scanout_model::imports::Imports;
#[cfg(feature = "unit-tests")]
use wm_scanout_model::imports::MAX_IMPORTS;

use crate::commit::syncobj::ShownAcquire;

use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use wm_buffer::dmabuf::Image;

use stilra_sys_dmabuf::dmabuf::{Access, export_sync_file, sync_file_ready};

#[cfg(feature = "unit-tests")]
mod tests;

/// The plane's sync file. Explicit work must finish or retain a fence the plane can
/// wait on; implicit export remains best-effort.
pub(super) fn acquire_fence(
    dmabuf: BorrowedFd<'_>,
    acquire: ShownAcquire<BorrowedFd<'_>>,
    accepts_fence: bool,
) -> io::Result<Option<OwnedFd>> {
    match acquire {
        ShownAcquire::Implicit => {}
        ShownAcquire::Signaled => return Ok(None),
        ShownAcquire::Fence(fence) if !accepts_fence => {
            if sync_file_ready(fence)? {
                return Ok(None);
            }

            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "plane cannot wait on an explicit acquire fence",
            ));
        }
        ShownAcquire::Fence(fence) => return fence.try_clone_to_owned().map(Some),
    }

    let Ok(fence) = export_sync_file(dmabuf, Access::Read) else {
        return Ok(None);
    };

    Ok(match sync_file_ready(fence.as_fd()) {
        Ok(true) => None,
        _ => Some(fence),
    })
}

/// The framebuffer import view of a client dma-buf.
pub(super) fn fb_source(image: &Image) -> FbSource<'_> {
    let mut planes = [None; 4];

    for (slot, plane) in planes.iter_mut().zip(image.memory_planes()) {
        *slot = Some(plane);
    }

    FbSource {
        width: image.width as u32,
        height: image.height as u32,
        format: image.format,
        modifier: image.modifier,
        planes,
    }
}
