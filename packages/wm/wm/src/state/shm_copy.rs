//! Large shm commits copied into upload staging on a worker thread.
//!
//! `State::defer_dma` starts the copy of a textured-only commit whose damage is at
//! least `THRESHOLD` bytes and queues the commit like a dma-buf behind an unsignalled
//! fence. The worker's eventfd is watched by the deferred-commit poll
//! (`linux_dmabuf::fence::TOKEN`), so a finished copy wakes `State::ready_dma`, and
//! the commit applies with the copied rows attached to its texture
//! (`State::commit_lazily`). The client's buffer is released when the commit applies,
//! after the copy.
//!
//! A surface has at most one copy running and one queued. A newer commit cancels the
//! queued copy and takes over its damage; the superseded commit becomes ready with the
//! newer one and applies just before it, in the same dispatch, so no frame shows it
//! without its pixels. Only commits with no timing constraint and no subsurface tree
//! supersede or are superseded: anything else could hold the newer commit back.
//! Staging held by copies is bounded by `BYTES_LIMIT`; past it, or past the
//! per-surface bound, a commit copies on the event loop when it applies.
//!
//! Opt-in: `STILRA_SHM_COPY_THREAD=1` (read once). Unset or `0` keeps the inline copy
//! in `commit_lazily` with no queueing and no extra wake. The worker runs at the
//! default `SCHED_OTHER` priority, so a CPU-bound build cannot starve window updates
//! more than any other normal thread.

use super::{Rect, State};
use crate::handlers::Buffer;
use std::{
    cell::Cell,
    fs::File,
    os::fd::AsFd,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
};

use stilra_sys::{
    memory::Mapping,
    pool::Background,
    vk::{DetachedRows, RowsTarget},
};

use wayland_server::Resource;

mod start;

/// Commits whose damage copies at least this many bytes copy off the event loop.
pub(crate) const THRESHOLD: usize = 1 << 20;
/// Staging all unapplied copies may hold.
const BYTES_LIMIT: usize = 256 << 20;

/// Whether `STILRA_SHM_COPY_THREAD=1` turned the off-loop copy on.
pub(crate) fn enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

    *ENABLED.get_or_init(|| std::env::var_os("STILRA_SHM_COPY_THREAD").is_some_and(|v| v == "1"))
}

const QUEUED: u8 = 0;
const RUNNING: u8 = 1;
const CANCELLED: u8 = 2;

/// A deferred commit's hold on its copy: ready once its rows, or those of the commit
/// that superseded it, are in staging.
pub(crate) struct Ticket {
    id: u64,
    ready: Rc<Cell<bool>>,
}

impl Ticket {
    pub(crate) fn ready(&self) -> bool {
        self.ready.get()
    }
}

struct Part {
    source: usize,
    row: usize,
    target: RowsTarget,
}

struct Job {
    id: u64,
    surface: u32,
    state: Arc<AtomicU8>,
    file: Arc<File>,
    map: Arc<Mapping>,
    stride: usize,
    parts: Vec<Part>,
}

struct Done {
    id: u64,
    /// The worker wrote the destinations (false when cancelled before it started).
    ran: bool,
    ok: bool,
}

struct Record {
    id: u64,
    surface: u32,
    state: Arc<AtomicU8>,
    ready: Rc<Cell<bool>>,
    /// Superseded commits that become ready with this copy.
    joined: Vec<Rc<Cell<bool>>>,
    /// The commit's damage, clipped to its buffer, as copied.
    damage: Vec<Rect>,
    regions: Vec<(Rect, DetachedRows)>,
    /// Set when the worker reported: whether every row was read.
    result: Option<bool>,
    /// No timing constraint and no tree: it can apply in one dispatch with a newer commit.
    plain: bool,
    /// Cancelled for a newer commit, which copies its damage.
    superseded: bool,
}

impl Record {
    fn bytes(&self) -> usize {
        self.regions.iter().map(|(_, rows)| rows.bytes_len()).sum()
    }

    /// Queued or running on the worker.
    fn in_flight(&self) -> bool {
        self.result.is_none() && !self.superseded
    }
}

/// What a commit finds when it applies.
pub(crate) enum Prepared {
    /// Rows of `damage` from the commit's buffer, ready to attach.
    Copied {
        damage: Vec<Rect>,
        regions: Vec<(Rect, DetachedRows)>,
    },
    /// A newer commit applying in the same dispatch copies this one's damage.
    Superseded,
    /// The copy failed, never ran or is unknown: copy on the event loop.
    Inline(Vec<(Rect, DetachedRows)>),
}

#[derive(Default)]
pub(crate) struct ShmCopies {
    worker: Option<Background<Done, Job>>,
    records: Vec<Record>,
    finished: Vec<Done>,
    next: u64,
    /// Record count last traced (`State::trace_shm_copies`).
    reported: usize,
}

impl Drop for ShmCopies {
    fn drop(&mut self) {
        for record in &self.records {
            let _ = cancel(&record.state);
        }

        // Joins the worker before the staging it writes is freed.
        self.worker = None;
    }
}

impl ShmCopies {
    /// Copies of surface `id` that are queued or running, for the commit digest.
    pub(crate) fn in_flight(&self, id: u32) -> usize {
        let records = self.records.iter();
        records.filter(|r| r.surface == id && r.in_flight()).count()
    }

    fn bytes(&self) -> usize {
        self.records.iter().map(Record::bytes).sum()
    }

    /// Collects finished copies and frees the staging of copies whose commit is gone.
    pub(crate) fn collect(&mut self, gpu: Option<&mut crate::gpu::Renderer>) {
        if let Some(worker) = &self.worker {
            worker.finished(&mut self.finished);
        }

        for done in self.finished.drain(..) {
            let Some(record) = self.records.iter_mut().find(|r| r.id == done.id) else {
                continue;
            };

            if done.ran {
                record.result = Some(done.ok);
                record.ready.set(true);
                record.joined.drain(..).for_each(|ready| ready.set(true));
            }
        }

        self.sweep(gpu);
    }

    /// Frees the records whose commit was dropped (surface destroyed, protocol error)
    /// once the worker no longer writes them.
    pub(crate) fn sweep(&mut self, mut gpu: Option<&mut crate::gpu::Renderer>) {
        let orphans = self
            .records
            .extract_if(.., |r| Rc::strong_count(&r.ready) == 1 && !r.in_flight())
            .collect::<Vec<_>>();

        for record in orphans {
            give_back(&mut gpu, record.surface, record.regions);
        }
    }

    /// Hands the commit holding `ticket` its copy; `Inline` when it has none.
    pub(crate) fn take(&mut self, ticket: &Ticket) -> Prepared {
        let Some(index) = self.records.iter().position(|r| r.id == ticket.id) else {
            return Prepared::Inline(Vec::new());
        };

        if self.records[index].in_flight() && !cancel(&self.records[index].state) {
            // The worker still writes it: `sweep` frees it once collected.
            return Prepared::Inline(Vec::new());
        }

        let record = self.records.remove(index);

        match record.result {
            _ if record.superseded => Prepared::Superseded,
            Some(true) => Prepared::Copied {
                damage: record.damage,
                regions: record.regions,
            },
            _ => Prepared::Inline(record.regions),
        }
    }

    /// The commit holding `ticket` applied without using its copy.
    pub(crate) fn forget(&mut self, ticket: &Ticket, gpu: Option<&mut crate::gpu::Renderer>) {
        let surface = self.records.iter().find(|r| r.id == ticket.id);
        let surface = surface.map_or(0, |r| r.surface);
        let mut gpu = gpu;

        match self.take(ticket) {
            Prepared::Copied { regions, .. } | Prepared::Inline(regions) => {
                give_back(&mut gpu, surface, regions);
            }
            Prepared::Superseded => {}
        }
    }

    /// The newest queued copy of `surface` that a plain commit may supersede.
    fn queued(&self, surface: u32) -> Option<usize> {
        self.records
            .iter()
            .rposition(|r| r.surface == surface && r.in_flight())
            .filter(|&index| self.records[index].state.load(Ordering::Acquire) == QUEUED)
    }
}

/// Moves the worker's claim on `state` to cancelled; false once it started.
fn cancel(state: &AtomicU8) -> bool {
    state
        .compare_exchange(QUEUED, CANCELLED, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
}

fn give_back(
    gpu: &mut Option<&mut crate::gpu::Renderer>,
    surface: u32,
    regions: Vec<(Rect, DetachedRows)>,
) {
    if let Some(gpu) = gpu {
        for (_, rows) in regions {
            gpu.commit_return(surface, rows);
        }
    }
}

/// Damage of `damage` inside `bounds`, as `State::commit_lazily` copies it.
pub(crate) fn clipped(damage: impl Iterator<Item = Rect>, bounds: Rect) -> Vec<Rect> {
    damage
        .map(|damage| damage.clip(bounds))
        .filter(|damage| damage.w != 0 && damage.h != 0)
        .collect()
}

fn rect_bytes(rects: &[Rect]) -> usize {
    rects.iter().map(|r| r.w as usize * r.h as usize * 4).sum()
}

/// Worker body: reads each part's rows from the pool file into its staging.
fn run(job: Job) -> Done {
    if job
        .state
        .compare_exchange(QUEUED, RUNNING, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Done {
            id: job.id,
            ran: false,
            ok: false,
        };
    }

    let bytes = job
        .parts
        .iter()
        .map(|part| part.target.bytes_len())
        .sum::<usize>();
    let _span = stilra_trace::profile::span!("shm-copy", [job.surface.into(), bytes as u64, 0, 0]);
    let mut ok = true;

    for mut part in job.parts {
        // Zeroes a new buffer even after a failed part, so it can be pooled.
        let rows = part.target.bytes();

        if ok {
            let rows = rows
                .chunks_exact_mut(part.row)
                .map(|row| [row, Default::default(), Default::default()]);
            ok = job
                .map
                .scatter_rows(job.file.as_fd(), part.source, job.stride, part.row, rows);
        }
    }

    Done {
        id: job.id,
        ran: true,
        ok,
    }
}
