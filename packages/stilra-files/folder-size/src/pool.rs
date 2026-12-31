//! Persistent worker pool for concurrent, shallow-first folder size measurements.

use std::{
    io,
    num::NonZeroUsize,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::{self, JoinHandle},
};

use stilra_app_runtime::WorkerPool;

use super::{
    FolderSizePriority, FolderSizeReply, FolderSizeRequest,
    job::ScanJob,
    queue::{PooledJob, Queues, WorkItem},
    walk::{DeferredDir, WalkContext, WorkerScratch, scan_entry},
};

/// Minimum and maximum persistent worker threads for folder measurement.
const MIN_WORKERS: usize = 2;
const MAX_WORKERS: usize = 6;
/// Gentle positive nice value (normal `SCHED_OTHER`, never `SCHED_IDLE`).
const WORKER_NICE: i32 = 10;
/// Default interval between interim running-total updates for cold foreground folders (~100ms).
const DEFAULT_PROGRESS_INTERVAL_NS: u64 = 100_000_000;

struct Shared {
    queues: Mutex<Queues>,
    ready: Condvar,
    /// Number of queued items in `tier0` + `tier1` so deep walks yield quickly to small folders.
    urgent: AtomicUsize,
    progress_interval_ns: u64,
    on_complete: Box<dyn Fn(FolderSizeReply) + Send + Sync>,
}

/// Persistent worker pool that measures multiple folders concurrently without head-of-line
/// blocking. Workers park on a condition variable when idle (0% CPU) and join cleanly on drop.
pub struct FolderSizePool {
    shared: Arc<Shared>,
    workers: Vec<JoinHandle<()>>,
}

impl FolderSizePool {
    /// Starts the persistent worker pool with `available_parallelism().clamp(2, 6)` threads.
    pub fn start(
        on_complete: impl Fn(FolderSizeReply) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        Self::start_with_progress_interval(DEFAULT_PROGRESS_INTERVAL_NS, on_complete)
    }

    /// Starts the persistent worker pool with a custom interim progress interval in nanoseconds
    /// (`0` disables interim progress updates).
    pub fn start_with_progress_interval(
        progress_interval_ns: u64,
        on_complete: impl Fn(FolderSizeReply) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let count = thread::available_parallelism()
            .map_or(MIN_WORKERS, NonZeroUsize::get)
            .clamp(MIN_WORKERS, MAX_WORKERS);
        let shared = Arc::new(Shared {
            queues: Mutex::new(Queues::default()),
            ready: Condvar::new(),
            urgent: AtomicUsize::new(0),
            progress_interval_ns,
            on_complete: Box::new(on_complete),
        });

        // Build `Self` before spawning so `Drop` shuts down and joins already-spawned threads
        // if a later spawn fails.
        let mut pool = Self {
            shared: Arc::clone(&shared),
            workers: Vec::with_capacity(count),
        };

        for index in 0..count {
            let state = Arc::clone(&shared);
            let handle = thread::Builder::new()
                .name(format!("files-size-{index}"))
                .spawn(move || worker_loop(state))?;
            pool.workers.push(handle);
        }

        Ok(pool)
    }

    /// Starts the pool and batches replies through a wake-driven runtime relay lane, coalescing
    /// superseded interim progress updates for the same `(generation, id)`.
    pub fn start_relay<R: Send + 'static>(
        workers: &WorkerPool<R>,
        wrap: impl Fn(Vec<FolderSizeReply>) -> R + Send + 'static,
    ) -> io::Result<Self> {
        let completed: Arc<Mutex<Vec<FolderSizeReply>>> = Arc::default();
        let drain = Arc::clone(&completed);
        let relay = workers.lane("files-folder-reply", 1, move |()| {
            let batch = drain
                .lock()
                .map(|mut pending| std::mem::take(&mut *pending))
                .unwrap_or_default();
            wrap(batch)
        })?;

        Self::start(move |reply| {
            if let Ok(mut pending) = completed.lock() {
                push_coalesced(&mut pending, reply);
            }

            if let Err(err) = relay.submit(()) {
                stilra_log::debug!(
                    "files-size",
                    error = err,
                    "folder size relay queue busy or closed"
                );
            }
        })
    }

    /// Submits one folder measurement request at foreground (`tier0`) or background priority.
    pub fn submit(&self, request: FolderSizeRequest) {
        let background = request.priority == FolderSizePriority::Background;
        let interval = if background {
            0
        } else {
            self.shared.progress_interval_ns
        };

        let job = Arc::new(PooledJob {
            scan: ScanJob::new(
                request.generation,
                request.id,
                request.path,
                true,
                interval,
                background,
            ),
            stop: request.stop,
        });
        let item = WorkItem {
            job,
            dir: DeferredDir {
                rel: Vec::new(),
                depth: 0,
                ancestors: [None, None],
                ancestor_ids: [None, None],
            },
        };

        if let Ok(mut queues) = self.shared.queues.lock() {
            if queues.shutdown {
                return;
            }

            if background {
                queues.background.push_back(item);
            } else {
                queues.tier0.push_back(item);
                self.shared.urgent.fetch_add(1, Ordering::Relaxed);
            }

            self.shared.ready.notify_one();
        }
    }
}

impl Drop for FolderSizePool {
    fn drop(&mut self) {
        if let Ok(mut queues) = self.shared.queues.lock() {
            queues.shutdown = true;
            queues.clear_all();
        }

        self.shared.ready.notify_all();

        for handle in self.workers.drain(..) {
            if handle.join().is_err() {
                stilra_log::warn!("files-size", "folder size worker thread panicked");
            }
        }
    }
}

fn push_coalesced(pending: &mut Vec<FolderSizeReply>, reply: FolderSizeReply) {
    if let Some(existing) = pending
        .iter_mut()
        .find(|prev| !prev.is_final && prev.generation == reply.generation && prev.id == reply.id)
    {
        *existing = reply;
    } else {
        pending.push(reply);
    }
}

fn worker_loop(shared: Arc<Shared>) {
    // Normal SCHED_OTHER with gentle niceness: runs immediately without starving compositor RT.
    if let Ok(tid) = u32::try_from(stilra_sys::scheduling::thread_id())
        && let Err(err) = stilra_sys::scheduling::set_thread_nice(tid, WORKER_NICE)
    {
        stilra_log::debug!(
            "files-size",
            error = err,
            "failed to set folder size worker nice"
        );
    }

    let mut scratch = WorkerScratch::new();
    let mut overflow = Vec::new();

    while let Some(item) = pop_item(&shared) {
        overflow.clear();

        if !item.job.stop.load(Ordering::Relaxed) && !item.job.scan.failed.load(Ordering::Relaxed) {
            let stop = &item.job.stop;
            let on_complete = &*shared.on_complete;
            let mut ctx = WalkContext {
                stop,
                urgent: &shared.urgent,
                scratch: &mut scratch,
                overflow: &mut overflow,
            };
            scan_entry(&item.job.scan, item.dir, &mut ctx, |scan| {
                maybe_emit_progress(scan, stop, on_complete);
            });
        }

        enqueue_overflow(&shared, &item.job, &mut overflow);

        if item.job.scan.remaining.fetch_sub(1, Ordering::AcqRel) == 1 {
            finish_job(&item.job, &*shared.on_complete);
        } else {
            maybe_emit_progress(&item.job.scan, &item.job.stop, &*shared.on_complete);
        }
    }
}

fn pop_item(shared: &Shared) -> Option<WorkItem> {
    let mut queues = shared.queues.lock().ok()?;

    loop {
        if queues.shutdown {
            return None;
        }

        if let Some((item, was_urgent)) = queues.pop() {
            if was_urgent {
                shared.urgent.fetch_sub(1, Ordering::Relaxed);
            }

            return Some(item);
        }

        queues = shared.ready.wait(queues).ok()?;
    }
}

fn enqueue_overflow(shared: &Shared, job: &Arc<PooledJob>, overflow: &mut Vec<DeferredDir>) {
    let added = overflow.len();
    if added == 0 || job.stop.load(Ordering::Relaxed) {
        return;
    }

    job.scan.remaining.fetch_add(added, Ordering::Relaxed);

    if let Ok(mut queues) = shared.queues.lock()
        && !queues.shutdown
    {
        let mut urgent_added = 0usize;

        for dir in overflow.drain(..) {
            if queues.push(WorkItem {
                job: Arc::clone(job),
                dir,
            }) {
                urgent_added += 1;
            }
        }

        if urgent_added > 0 {
            shared.urgent.fetch_add(urgent_added, Ordering::Relaxed);
        }

        if added > 1 {
            shared.ready.notify_all();
        } else {
            shared.ready.notify_one();
        }
    } else {
        job.scan.remaining.fetch_sub(added, Ordering::Relaxed);
    }
}

#[inline]
fn maybe_emit_progress(
    scan: &ScanJob,
    stop: &AtomicBool,
    on_complete: &(dyn Fn(FolderSizeReply) + Send + Sync),
) {
    if stop.load(Ordering::Relaxed) {
        return;
    }

    if let Some(bytes) = scan.take_progress_update() {
        on_complete(FolderSizeReply {
            generation: scan.generation,
            id: scan.id,
            bytes: Some(bytes),
            modified: None,
            subtrees: Vec::new(),
            is_final: false,
        });
    }
}

fn finish_job(job: &PooledJob, on_complete: &(dyn Fn(FolderSizeReply) + Send + Sync)) {
    if job.stop.load(Ordering::Relaxed) {
        return;
    }

    let (bytes, modified, subtrees) = if job.scan.failed.load(Ordering::Relaxed) {
        (None, None, Vec::new())
    } else {
        (
            Some(job.scan.total_bytes.load(Ordering::Relaxed)),
            job.scan.root_modified(),
            job.scan.collect_subtrees(),
        )
    };

    on_complete(FolderSizeReply {
        generation: job.scan.generation,
        id: job.scan.id,
        bytes,
        modified,
        subtrees,
        is_final: true,
    });
}
