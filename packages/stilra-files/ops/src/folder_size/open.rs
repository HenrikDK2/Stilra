//! Stepwise TOCTOU-safe directory opening relative to a scan's root descriptor.

use std::{
    ffi::{CStr, CString},
    io,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
};

use stilra_sys::stat_at::walk::{open_dir_at, stat_open_walk};

use super::job::ScanJob;

const ENFILE: i32 = 23;
const EMFILE: i32 = 24;

pub(super) enum OpenOutcome {
    Opened(OwnedFd),
    Missing,
    CrossMount,
    FdLimit,
    Failed,
}

/// Opens `rel` component-by-component from `job.root_fd()`, rejecting symlinks and
/// cross-mount transitions at every intermediate hop.
pub(super) fn open_deferred(job: &ScanJob, rel: &[CString]) -> OpenOutcome {
    let Some(root_fd) = job.root_fd() else {
        return OpenOutcome::Missing;
    };

    let device = job.device();
    let mut current: Option<OwnedFd> = None;

    for component in rel {
        let parent = current.as_ref().map_or(root_fd, AsFd::as_fd);

        match open_verified_child(parent, component, device) {
            OpenOutcome::Opened(fd) => current = Some(fd),
            other => return other,
        }
    }

    current.map_or(OpenOutcome::Failed, OpenOutcome::Opened)
}

/// Opens a direct child directory without following symlinks and verifies its opened
/// descriptor stays on `expected_device`.
pub(super) fn open_verified_child(
    parent: BorrowedFd<'_>,
    name: &CStr,
    expected_device: (u32, u32),
) -> OpenOutcome {
    let fd = match open_dir_at(parent, name) {
        Ok(fd) => fd,
        Err(error) if is_fd_exhausted(&error) => return OpenOutcome::FdLimit,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return OpenOutcome::Missing,
        Err(_) => return OpenOutcome::Failed,
    };

    let stat = match stat_open_walk(fd.as_fd()) {
        Ok(stat) => stat,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return OpenOutcome::Missing,
        Err(_) => return OpenOutcome::Failed,
    };

    if !stat.is_directory() {
        return OpenOutcome::Failed;
    }

    if stat.dev != expected_device {
        return OpenOutcome::CrossMount;
    }

    OpenOutcome::Opened(fd)
}

fn is_fd_exhausted(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(EMFILE | ENFILE))
}
