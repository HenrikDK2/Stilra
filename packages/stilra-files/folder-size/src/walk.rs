//! Zero-allocation dirfd-based recursive directory walker with stepwise TOCTOU-safe opens.

use std::{
    ffi::CString,
    io,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
};

use stilra_sys::stat_at::walk::{open_dir_path, read_dir_cstrs, stat_open_walk};

use super::{
    dirent::{ChildDir, DirScan, add_bytes, child_tracking, visit_dirent},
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

/// Per-worker mutable state and control flags passed into [`scan_entry`].
pub(super) struct WalkContext<'a> {
    pub stop: &'a AtomicBool,
    pub urgent: &'a AtomicUsize,
    pub scratch: &'a mut WorkerScratch,
    pub overflow: &'a mut Vec<DeferredDir>,
}

struct WalkRunner<'a, F> {
    stop: &'a AtomicBool,
    urgent: &'a AtomicUsize,
    budget: usize,
    scratch: &'a mut WorkerScratch,
    overflow: &'a mut Vec<DeferredDir>,
    on_progress: F,
}

struct WalkParams {
    depth: usize,
    inline_depth: usize,
    ancestors: Ancestors,
    ancestor_ids: AncestorIds,
}

/// Scans one queued directory and performs bounded inline DFS into small subtrees.
/// Remaining child directories are appended to `ctx.overflow`.
pub(super) fn scan_entry<F: Fn(&ScanJob)>(
    job: &ScanJob,
    item: DeferredDir,
    ctx: &mut WalkContext<'_>,
    on_progress: F,
) {
    if ctx.stop.load(Ordering::Relaxed) || job.failed.load(Ordering::Relaxed) {
        return;
    }

    let mut opened_child: Option<OwnedFd> = None;
    let dir_fd = if item.depth == 0 {
        let Some(root_fd) = open_root(job) else {
            return;
        };

        root_fd
    } else {
        match open_deferred(job, &item.rel) {
            OpenOutcome::Opened(fd) => {
                opened_child = Some(fd);
                let Some(ref owned) = opened_child else {
                    return;
                };
                owned.as_fd()
            }
            OpenOutcome::Missing | OpenOutcome::CrossMount => return,
            OpenOutcome::FdLimit | OpenOutcome::Failed => {
                job.taint_ancestors(item.ancestor_ids);
                return;
            }
        }
    };

    ctx.scratch.rel.clear();
    ctx.scratch.rel.extend(item.rel);

    let mut runner = WalkRunner {
        stop: ctx.stop,
        urgent: ctx.urgent,
        budget: INLINE_DIR_BUDGET,
        scratch: ctx.scratch,
        overflow: ctx.overflow,
        on_progress,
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

fn walk_fd<F: Fn(&ScanJob)>(
    job: &ScanJob,
    dir: BorrowedFd<'_>,
    params: WalkParams,
    runner: &mut WalkRunner<'_, F>,
) {
    if runner.stop.load(Ordering::Relaxed) {
        return;
    }

    let device = job.device();
    let mut scan = DirScan {
        bytes: 0,
        subdirs: Vec::new(),
        tainted: false,
    };
    let mut seen_entries = 0u32;
    let on_progress = &runner.on_progress;
    let read_result = read_dir_cstrs(dir, &mut runner.scratch.dirents, |name, _dtype| {
        if !runner.stop.load(Ordering::Relaxed) {
            visit_dirent(job, dir, name, device, &mut scan);
            seen_entries = seen_entries.wrapping_add(1);
            if seen_entries & 1023 == 0 {
                add_bytes(job, &params.ancestors, scan.bytes);
                scan.bytes = 0;
                on_progress(job);
            }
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

fn descend_children<F: Fn(&ScanJob)>(
    job: &ScanJob,
    dir: BorrowedFd<'_>,
    params: &WalkParams,
    subdirs: Vec<ChildDir>,
    runner: &mut WalkRunner<'_, F>,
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

        let foreground_override = !job.is_background() && (params.depth == 0 || job.is_tiny());
        let can_inline = !fan_out
            && !fd_exhausted
            && params.inline_depth + 1 < MAX_INLINE_DEPTH
            && runner.budget > 0
            && (foreground_override || runner.urgent.load(Ordering::Relaxed) == 0);

        if can_inline && let Some(name) = runner.scratch.rel.last() {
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
