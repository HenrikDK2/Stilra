//! Zero-allocation dirfd-based recursive directory walker with stepwise TOCTOU-safe opens.

use std::{
    ffi::{CStr, CString, OsStr},
    io,
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::ffi::OsStrExt,
    },
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
};

use stilra_sys::stat_at::walk::{open_dir_path, read_dir_cstrs, stat_cstr_at, stat_open_walk};

use super::{
    job::{AncestorIds, ScanJob},
    open::{OpenOutcome, open_deferred, open_verified_child},
};

/// Reused `getdents64` buffer size per worker thread.
const DIRENT_BUF_LEN: usize = 32 * 1024;
/// Maximum nested open directory descriptors held per worker thread during inline DFS.
const MAX_INLINE_DEPTH: usize = 16;
/// Maximum subdirectories scanned inline before yielding back to the scheduler.
const INLINE_DIR_BUDGET: usize = 16;

pub(super) type Ancestors = [Option<Arc<AtomicU64>>; 2];

pub(super) struct DeferredDir {
    /// Directory components relative to `ScanJob::root_fd` (empty for root).
    pub rel: Vec<CString>,
    pub depth: usize,
    pub ancestors: Ancestors,
    pub ancestor_ids: AncestorIds,
}

struct ChildDir {
    name: CString,
    modified: Option<i64>,
}

/// Reusable scratch buffers kept per worker thread to avoid heap allocations per directory.
pub(super) struct WorkerScratch {
    dirents: Vec<u8>,
    rel: Vec<CString>,
}

impl WorkerScratch {
    pub(super) fn new() -> Self {
        Self {
            dirents: vec![0u8; DIRENT_BUF_LEN],
            rel: Vec::with_capacity(32),
        }
    }
}

struct WalkRunner<'a> {
    stop: &'a AtomicBool,
    urgent: &'a AtomicUsize,
    budget: usize,
    scratch: &'a mut WorkerScratch,
    overflow: &'a mut Vec<DeferredDir>,
}

struct WalkParams {
    depth: usize,
    inline_depth: usize,
    ancestors: Ancestors,
    ancestor_ids: AncestorIds,
}

struct DirScan {
    bytes: u64,
    subdirs: Vec<ChildDir>,
    tainted: bool,
}

/// Scans one queued directory and performs bounded inline DFS into small subtrees.
/// Remaining child directories are appended to `overflow`.
pub(super) fn scan_entry(
    job: &ScanJob,
    item: DeferredDir,
    stop: &AtomicBool,
    urgent: &AtomicUsize,
    scratch: &mut WorkerScratch,
    overflow: &mut Vec<DeferredDir>,
) {
    if stop.load(Ordering::Relaxed) || job.failed.load(Ordering::Relaxed) {
        return;
    }

    let opened_child: Option<OwnedFd>;
    let dir_fd = if item.depth == 0 {
        let Some(root_fd) = open_root(job) else {
            return;
        };

        opened_child = None;
        root_fd
    } else {
        match open_deferred(job, &item.rel) {
            OpenOutcome::Opened(fd) => {
                opened_child = Some(fd);
                opened_child.as_ref().expect("opened child fd").as_fd()
            }
            OpenOutcome::Missing | OpenOutcome::CrossMount => return,
            OpenOutcome::FdLimit | OpenOutcome::Failed => {
                job.taint_ancestors(item.ancestor_ids);
                return;
            }
        }
    };

    scratch.rel.clear();
    scratch.rel.extend(item.rel);

    let mut runner = WalkRunner {
        stop,
        urgent,
        budget: INLINE_DIR_BUDGET,
        scratch,
        overflow,
    };
    let params = WalkParams {
        depth: item.depth,
        inline_depth: 0,
        ancestors: item.ancestors,
        ancestor_ids: item.ancestor_ids,
    };

    walk_fd(job, dir_fd, params, &mut runner);
    drop(opened_child);
}

fn open_root(job: &ScanJob) -> Option<BorrowedFd<'_>> {
    let Ok(fd) = open_dir_path(&job.root_path) else {
        job.failed.store(true, Ordering::Relaxed);
        return None;
    };

    let Ok(stat) = stat_open_walk(fd.as_fd()) else {
        job.failed.store(true, Ordering::Relaxed);
        return None;
    };

    if !stat.is_directory() {
        job.failed.store(true, Ordering::Relaxed);
        return None;
    }

    let modified = (stat.modified >= 0).then_some(stat.modified);
    job.set_root(fd, stat.dev, modified);

    let Some(root_fd) = job.root_fd() else {
        job.failed.store(true, Ordering::Relaxed);
        return None;
    };

    Some(root_fd)
}

fn walk_fd(job: &ScanJob, dir: BorrowedFd<'_>, params: WalkParams, runner: &mut WalkRunner<'_>) {
    if runner.stop.load(Ordering::Relaxed) {
        return;
    }

    let device = job.device();
    let mut scan = DirScan {
        bytes: 0,
        subdirs: Vec::new(),
        tainted: false,
    };
    let read_result = read_dir_cstrs(dir, &mut runner.scratch.dirents, |name, _dtype| {
        if !runner.stop.load(Ordering::Relaxed) {
            visit_dirent(job, dir, name, device, &mut scan);
        }
    });

    if scan.tainted {
        job.taint_ancestors(params.ancestor_ids);
    }

    if let Err(error) = read_result {
        if params.depth == 0 {
            job.failed.store(true, Ordering::Relaxed);
        } else if error.kind() != io::ErrorKind::NotFound {
            job.taint_ancestors(params.ancestor_ids);
        }

        return;
    }

    add_bytes(job, &params.ancestors, scan.bytes);

    if scan.subdirs.is_empty() || runner.stop.load(Ordering::Relaxed) {
        return;
    }

    job.discovered_dirs
        .fetch_add(scan.subdirs.len(), Ordering::Relaxed);
    descend_children(job, dir, &params, scan.subdirs, runner);
}

fn descend_children(
    job: &ScanJob,
    dir: BorrowedFd<'_>,
    params: &WalkParams,
    subdirs: Vec<ChildDir>,
    runner: &mut WalkRunner<'_>,
) {
    // Fan out wide roots so other workers parallelize them and small roots stay ahead.
    let fan_out = params.depth == 0 && subdirs.len() > 1;
    let mut fd_exhausted = false;

    for child in subdirs {
        if runner.stop.load(Ordering::Relaxed) {
            return;
        }

        runner.scratch.rel.push(child.name);
        let (child_ancestors, child_ids) = child_tracking(
            job,
            &runner.scratch.rel,
            params.depth,
            child.modified,
            &params.ancestors,
            params.ancestor_ids,
        );

        let can_inline = !fan_out
            && !fd_exhausted
            && params.inline_depth + 1 < MAX_INLINE_DEPTH
            && runner.budget > 0
            && (params.depth == 0 || runner.urgent.load(Ordering::Relaxed) == 0 || job.is_tiny());

        if can_inline {
            let name = runner.scratch.rel.last().expect("pushed child name");

            match open_verified_child(dir, name, job.device()) {
                OpenOutcome::Opened(child_fd) => {
                    runner.budget -= 1;
                    let next = WalkParams {
                        depth: params.depth + 1,
                        inline_depth: params.inline_depth + 1,
                        ancestors: child_ancestors,
                        ancestor_ids: child_ids,
                    };
                    walk_fd(job, child_fd.as_fd(), next, runner);
                    runner.scratch.rel.pop();
                    continue;
                }
                OpenOutcome::FdLimit => fd_exhausted = true,
                OpenOutcome::Missing | OpenOutcome::CrossMount => {
                    runner.scratch.rel.pop();
                    continue;
                }
                OpenOutcome::Failed => {
                    job.taint_ancestors(child_ids);
                    runner.scratch.rel.pop();
                    continue;
                }
            }
        }

        runner.overflow.push(DeferredDir {
            rel: runner.scratch.rel.clone(),
            depth: params.depth + 1,
            ancestors: child_ancestors,
            ancestor_ids: child_ids,
        });
        runner.scratch.rel.pop();
    }
}

fn visit_dirent(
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

fn child_tracking(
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

fn add_bytes(job: &ScanJob, ancestors: &Ancestors, bytes: u64) {
    if bytes == 0 {
        return;
    }

    job.total_bytes.fetch_add(bytes, Ordering::Relaxed);

    for counter in ancestors.iter().flatten() {
        counter.fetch_add(bytes, Ordering::Relaxed);
    }
}
