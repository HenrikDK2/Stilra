//! Standalone synchronous recursive folder measurement using `stat_at::walk`.

use std::{
    num::NonZeroUsize,
    path::Path,
    sync::{
        Condvar, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
};

use super::{
    job::ScanJob,
    walk::{DeferredDir, WalkContext, WorkerScratch, scan_entry},
};

/// Maximum workers spawned for standalone synchronous `measure`.
const MAX_SYNC_WORKERS: usize = 6;

#[derive(Default)]
struct SyncQueue {
    dirs: Vec<DeferredDir>,
    busy: usize,
}

/// Standalone synchronous measurement using `stat_at::walk` (normal `SCHED_OTHER`).
pub(super) fn measure_sync(path: &Path, stop: &AtomicBool) -> Option<u64> {
    if stop.load(Ordering::Relaxed) {
        return None;
    }

    let _stall = stilra_log::StallGuard::start("files-size", "measure_sync", 500);

    let job = ScanJob::new(0, 0, path.to_owned(), false, 0, false);
    let urgent = AtomicUsize::new(0);
    let mut scratch = WorkerScratch::new();
    let mut overflow = Vec::new();
    let mut ctx = WalkContext {
        stop,
        urgent: &urgent,
        scratch: &mut scratch,
        overflow: &mut overflow,
    };

    scan_entry(
        &job,
        DeferredDir {
            rel: Vec::new(),
            depth: 0,
            ancestors: [None, None],
            ancestor_ids: [None, None],
        },
        &mut ctx,
        |_| {},
    );

    if job.failed.load(Ordering::Relaxed) || stop.load(Ordering::Relaxed) {
        return None;
    }

    if overflow.is_empty() {
        return Some(job.total_bytes.into_inner());
    }

    let workers = thread::available_parallelism()
        .map_or(2, NonZeroUsize::get)
        .clamp(2, MAX_SYNC_WORKERS)
        .min(overflow.len());
    let queue = Mutex::new(SyncQueue {
        dirs: overflow,
        busy: 0,
    });
    let ready = Condvar::new();

    thread::scope(|scope| {
        for _ in 1..workers {
            if let Err(err) = thread::Builder::new()
                .name("files-folder-walk".into())
                .spawn_scoped(scope, || {
                    sync_worker(&job, &queue, &ready, &urgent, stop);
                })
            {
                stilra_log::warn!(
                    "files-size",
                    error = err,
                    "failed to spawn sync folder-size worker"
                );
            }
        }

        sync_worker(&job, &queue, &ready, &urgent, stop);
    });

    if stop.load(Ordering::Relaxed) || job.failed.load(Ordering::Relaxed) {
        return None;
    }

    Some(job.total_bytes.into_inner())
}

fn sync_worker(
    job: &ScanJob,
    queue: &Mutex<SyncQueue>,
    ready: &Condvar,
    urgent: &AtomicUsize,
    stop: &AtomicBool,
) {
    let mut scratch = WorkerScratch::new();
    let mut overflow = Vec::new();

    loop {
        if stop.load(Ordering::Relaxed) {
            ready.notify_all();
            return;
        }

        let Some(item) = pop_next(queue, ready, stop) else {
            return;
        };

        overflow.clear();
        let mut ctx = WalkContext {
            stop,
            urgent,
            scratch: &mut scratch,
            overflow: &mut overflow,
        };
        scan_entry(job, item, &mut ctx, |_| {});

        let Ok(mut state) = queue.lock() else {
            return;
        };

        state.busy -= 1;
        state.dirs.append(&mut overflow);
        ready.notify_all();
    }
}

fn pop_next(queue: &Mutex<SyncQueue>, ready: &Condvar, stop: &AtomicBool) -> Option<DeferredDir> {
    let mut state = queue.lock().ok()?;

    loop {
        if stop.load(Ordering::Relaxed) {
            return None;
        }

        if let Some(dir) = state.dirs.pop() {
            state.busy += 1;
            return Some(dir);
        }

        if state.busy == 0 {
            return None;
        }

        state = ready.wait(state).ok()?;
    }
}
