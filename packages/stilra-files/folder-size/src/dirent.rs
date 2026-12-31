//! Per-entry stat accounting and subtree tracking helpers for [`super::walk`].

use std::{
    ffi::{CStr, CString, OsStr},
    io,
    os::{fd::BorrowedFd, unix::ffi::OsStrExt},
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};

use stilra_sys::stat_at::walk::stat_cstr_at;

use super::{
    job::{AncestorIds, ScanJob},
    walk::Ancestors,
};

pub(super) struct ChildDir {
    pub name: CString,
    pub modified: Option<i64>,
}

pub(super) struct DirScan {
    pub bytes: u64,
    pub subdirs: Vec<ChildDir>,
    pub tainted: bool,
}

pub(super) fn visit_dirent(
    job: &ScanJob,
    dir: BorrowedFd<'_>,
    name: &CStr,
    device: (u32, u32),
    scan: &mut DirScan,
) {
    let stat = match stat_cstr_at(dir, name) {
        Ok(stat) => stat,
        Err(error) => {
            if error.kind() != io::ErrorKind::NotFound {
                scan.tainted = true;
            }

            return;
        }
    };

    if stat.is_directory() {
        if stat.dev == device {
            scan.subdirs.push(ChildDir {
                name: name.to_owned(),
                modified: (stat.modified >= 0).then_some(stat.modified),
            });
        }

        return;
    }

    if stat.nlink > 1 && !job.record_hardlink(stat.dev, stat.ino) {
        scan.tainted = true;
        return;
    }

    scan.bytes = scan.bytes.saturating_add(stat.size);
}

pub(super) fn child_tracking(
    job: &ScanJob,
    rel: &[CString],
    parent_depth: usize,
    modified: Option<i64>,
    parent_ancestors: &Ancestors,
    parent_ids: AncestorIds,
) -> (Ancestors, AncestorIds) {
    if parent_depth >= 2 {
        return (parent_ancestors.clone(), parent_ids);
    }

    let full_path = join_rel(&job.root_path, rel);
    let Some((idx, counter)) = job.register_subtree(full_path, modified) else {
        return (parent_ancestors.clone(), parent_ids);
    };

    let mut next_ancestors = parent_ancestors.clone();
    let mut next_ids = parent_ids;
    next_ancestors[parent_depth] = Some(counter);
    next_ids[parent_depth] = Some(idx);

    (next_ancestors, next_ids)
}

fn join_rel(root: &Path, rel: &[CString]) -> PathBuf {
    let mut path = root.to_owned();

    for component in rel {
        path.push(OsStr::from_bytes(component.to_bytes()));
    }

    path
}

pub(super) fn add_bytes(job: &ScanJob, ancestors: &Ancestors, bytes: u64) {
    if bytes == 0 {
        return;
    }

    job.total_bytes.fetch_add(bytes, Ordering::Relaxed);

    for counter in ancestors.iter().flatten() {
        counter.fetch_add(bytes, Ordering::Relaxed);
    }
}
