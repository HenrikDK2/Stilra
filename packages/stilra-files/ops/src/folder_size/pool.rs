//! Persistent worker pool for concurrent, shallow-first folder size measurements.

use std::{
    collections::VecDeque,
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
    FolderSizeReply, FolderSizeRequest,
    job::ScanJob,
    walk::{DeferredDir, WorkerScratch, scan_entry},
};

/// Minimum and maximum persistent worker threads for folder measurement.
const MIN_WORKERS: usize = 2;
const MAX_WORKERS: usize = 6;
/// Gentle positive nice value (normal `SCHED_OTHER`, never `SCHED_IDLE`).
const WORKER_NICE: i32 = 10;

struct PooledJob {
    scan: ScanJob,
    stop: Arc<AtomicBool>,
}

struct WorkItem {
    job: Arc<PooledJob>,
    dir: DeferredDir,
}

#[derive(Default)]
struct Queues {
    /// Depth-0 newly submitted root folders (always run first).
    tier0: VecDeque<WorkItem>,
    /// Subdirectories of tiny folders (<= 8 discovered subdirs).
    tier1: VecDeque<WorkItem>,
    /// Subdirectories of medium folders (<= 64 discovered subdirs).
    tier2: VecDeque<WorkItem>,
    /// Subdirectories of large folders (> 64 discovered subdirs).
    tier3: VecDeque<WorkItem>,
    shutdown: bool,
}

impl Queues {
    fn pop(&mut self) -> Option<(WorkItem, bool)> {
        if let Some(item) = self.tier0.pop_front() {
            return Some((item, true));
        }

        if let Some(item) = self.tier1.pop_front() {
            return Some((item, true));
        }

        if let Some(item) = self.tier2.pop_front() {
            return Some((item, false));
        }

        self.tier3.pop_front().map(|item| (item, false))
    }

    fn push(&mut self, item: WorkItem) -> bool {
        if item.dir.depth == 0 {
            self.tier0.push_back(item);
            return true;
        }

        let discovered = item.job.scan.discovered_dirs.load(Ordering::Relaxed);

        if discovered <= 8 {
            self.tier1.push_back(item);
            true
        } else if discovered <= 64 {
            self.tier2.push_back(item);
            false
        } else {
            self.tier3.push_back(item);
            false
        }
    }
}

struct Shared {
    queues: Mutex<Queues>,
    ready: Condvar,
    /// Number of queued items in `tier0` + `tier1` so deep walks yield quickly to small folders.
    urgent: AtomicUsize,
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
        let count = thread::available_parallelism()
            .map_or(MIN_WORKERS, NonZeroUsize::get)
            .clamp(MIN_WORKERS, MAX_WORKERS);
        let shared = Arc::new(Shared {
            queues: Mutex::new(Queues::default()),
            ready: Condvar::new(),
            urgent: AtomicUsize::new(0),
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

    /// Starts the pool and batches completed replies through a wake-driven runtime relay lane.
    pub(crate) fn start_relay<R: Send + 'static>(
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
                pending.push(reply);
            }

            let _ = relay.submit(());
        })
    }

    /// Submits one folder measurement request at root priority (`tier0`).
    pub fn submit(&self, request: FolderSizeRequest) {
        let job = Arc::new(PooledJob {
            scan: ScanJob::new(request.generation, request.id, request.path, true),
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

            queues.tier0.push_back(item);
            self.shared.urgent.fetch_add(1, Ordering::Relaxed);
            self.shared.ready.notify_one();
        }
    }
}

impl Drop for FolderSizePool {
    fn drop(&mut self) {
        if let Ok(mut queues) = self.shared.queues.lock() {
            queues.shutdown = true;
            queues.tier0.clear();
            queues.tier1.clear();
            queues.tier2.clear();
            queues.tier3.clear();
        }

        self.shared.ready.notify_all();

        for handle in self.workers.drain(..) {
            let _ = handle.join();
        }
    }
}

fn worker_loop(shared: Arc<Shared>) {
    // Normal SCHED_OTHER with gentle niceness: runs immediately without starving compositor RT.
    if let Ok(tid) = u32::try_from(stilra_sys::scheduling::thread_id()) {
        let _ = stilra_sys::scheduling::set_thread_nice(tid, WORKER_NICE);
    }

    let mut scratch = WorkerScratch::new();
    let mut overflow = Vec::new();

    while let Some(item) = pop_item(&shared) {
        overflow.clear();

        if !item.job.stop.load(Ordering::Relaxed) && !item.job.scan.failed.load(Ordering::Relaxed) {
            scan_entry(
                &item.job.scan,
                item.dir,
                &item.job.stop,
                &shared.urgent,
                &mut scratch,
                &mut overflow,
            );
        }

        enqueue_overflow(&shared, &item.job, &mut overflow);

        if item.job.scan.remaining.fetch_sub(1, Ordering::AcqRel) == 1 {
            finish_job(&item.job, &*shared.on_complete);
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
    });
}
