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
//! On by default; `STILRA_SHM_COPY_THREAD=0` (read once) keeps the inline copy
//! in `commit_lazily` with no queueing and no extra wake. The worker runs at the
//! default `SCHED_OTHER` priority, so a CPU-bound build cannot starve window updates
//! more than any other normal thread.

use super::{PixelStorage, Rect, State};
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

use stilra_sys::memory::Mapping;
use stilra_sys_dmabuf::pool::Background;
use stilra_sys_vulkan::vk::{DetachedRows, RowsTarget};

use wayland_server::Resource;

pub(crate) mod diff;
mod packed;
mod run;
mod start;

pub(crate) use diff::RowDiff;
#[cfg(feature = "unit-tests")]
pub(crate) use packed::copy_into;
pub(crate) use packed::copy_mapping;
use run::run;

/// Commits whose damage copies at least this many bytes copy off the event loop.
pub(crate) const THRESHOLD: usize = 1 << 20;
/// Staging all unapplied copies may hold.
const BYTES_LIMIT: usize = 256 << 20;

/// Whether the off-loop copy is on: always, unless `STILRA_SHM_COPY_THREAD=0`.
pub(crate) fn enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

    *ENABLED.get_or_init(|| std::env::var_os("STILRA_SHM_COPY_THREAD").is_none_or(|v| v != "0"))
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

struct PixelJob {
    source: usize,
    row: usize,
    pixels: PixelStorage,
}

struct Job {
    id: u64,
    surface: u32,
    state: Arc<AtomicU8>,
    file: Arc<File>,
    map: Arc<Mapping>,
    stride: usize,
    parts: Vec<Part>,
    /// Full-image copy into fresh `PixelStorage` for a resize or initial commit.
    pixel_job: Option<PixelJob>,
    /// Diff the rows before copying; with no parts, instead of copying.
    diff: Option<diff::Request>,
}

struct Done {
    id: u64,
    /// The worker wrote the destinations (false when cancelled before it started).
    ran: bool,
    ok: bool,
    diff: Option<RowDiff>,
    pixels: Option<PixelStorage>,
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
    /// Dimensions and filled storage of a full-image `PixelJob`.
    pixel_size: Option<(i32, i32)>,
    pixels: Option<PixelStorage>,
    /// Set when the worker reported: whether every row was read.
    result: Option<bool>,
    /// No timing constraint and no tree: it can apply in one dispatch with a newer commit.
    plain: bool,
    /// Cancelled for a newer commit, which copies its damage.
    superseded: bool,
    /// The worker's row diff, when the job carried the row table.
    diff: Option<RowDiff>,
}

impl Record {
    fn bytes(&self) -> usize {
        let staging: usize = self.regions.iter().map(|(_, rows)| rows.bytes_len()).sum();
        let pixels = self
            .pixel_size
            .map_or(0, |(w, h)| w.max(0) as usize * h.max(0) as usize * 4);

        staging + pixels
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
        diff: Option<RowDiff>,
    },
    /// The rows of `damage` were hashed, not copied: `diff.bands` are the changed ones.
    Hashed {
        damage: Vec<Rect>,
        regions: Vec<(Rect, DetachedRows)>,
        diff: RowDiff,
    },
    /// Full image copied into fresh `PixelStorage` off the event loop.
    Pixels {
        width: i32,
        height: i32,
        pixels: PixelStorage,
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

    /// Whether any background SHM copy is still queued or running.
    #[cfg(feature = "testing")]
    pub(crate) fn any_in_flight(&self) -> bool {
        self.records.iter().any(Record::in_flight)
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
                record.diff = done.diff;
                record.pixels = done.pixels;
                record.ready.set(true);
                record.joined.drain(..).for_each(|ready| ready.set(true));
            }
        }

        self.sweep(gpu);
    }

    /// Withdraws abandoned queued jobs; a job already taken by the worker keeps
    /// its destinations until completion. Joined commits can still need its result.
    pub(crate) fn sweep(&mut self, mut gpu: Option<&mut crate::gpu::Renderer>) {
        let worker = self.worker.as_ref();
        let orphans = self
            .records
            .extract_if(.., |r| {
                Rc::strong_count(&r.ready) == 1
                    && (!r.in_flight()
                        || (r.joined.is_empty()
                            && worker.is_some_and(|worker| {
                                worker.remove_queued(|job| job.id == r.id).is_some()
                            })))
            })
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

        if self.records[index].in_flight() && !self.cancel_queued(ticket.id) {
            // The worker still writes it: `sweep` frees it once collected.
            return Prepared::Inline(Vec::new());
        }

        let record = self.records.remove(index);

        match record.result {
            _ if record.superseded => Prepared::Superseded,
            Some(true) => {
                if let (Some((width, height)), Some(pixels)) = (record.pixel_size, record.pixels) {
                    return Prepared::Pixels {
                        width,
                        height,
                        pixels,
                    };
                }

                match record.diff {
                    Some(diff) if diff.bands.is_some() => Prepared::Hashed {
                        damage: record.damage,
                        regions: record.regions,
                        diff,
                    },
                    diff => Prepared::Copied {
                        damage: record.damage,
                        regions: record.regions,
                        diff,
                    },
                }
            }
            _ => Prepared::Inline(record.regions),
        }
    }

    /// The commit holding `ticket` applied without using its copy.
    pub(crate) fn forget(&mut self, ticket: &Ticket, gpu: Option<&mut crate::gpu::Renderer>) {
        let surface = self.records.iter().find(|r| r.id == ticket.id);
        let surface = surface.map_or(0, |r| r.surface);
        let mut gpu = gpu;

        match self.take(ticket) {
            Prepared::Copied { regions, .. }
            | Prepared::Hashed { regions, .. }
            | Prepared::Inline(regions) => {
                give_back(&mut gpu, surface, regions);
            }
            Prepared::Pixels { .. } | Prepared::Superseded => {}
        }
    }

    /// Drop the entire queued job before returning its staging. Just changing
    /// its state leaves the row targets borrowed until the worker catches up,
    /// so DetachedRows would have to leak the mappings to protect the writer.
    fn cancel_queued(&self, id: u64) -> bool {
        self.worker
            .as_ref()
            .and_then(|worker| worker.remove_queued(|job| job.id == id))
            .is_some()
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
    clipped_rects(damage, bounds).collect()
}

pub(super) fn clipped_rects(
    damage: impl Iterator<Item = Rect>,
    bounds: Rect,
) -> impl Iterator<Item = Rect> {
    damage
        .map(move |damage| damage.clip(bounds))
        .filter(|damage| damage.w != 0 && damage.h != 0)
}

fn rect_bytes(rect: &Rect) -> usize {
    rect.w as usize * rect.h as usize * 4
}

/// Only the threshold matters here. Superseding a queued copy can still change
/// the damage before we collect the rectangles for the worker.
fn large_damage(damage: impl Iterator<Item = Rect>, bounds: Rect) -> bool {
    let mut bytes = 0;
    clipped_rects(damage, bounds).any(|rect| {
        bytes += rect_bytes(&rect);
        bytes >= THRESHOLD
    })
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;

    #[stilra_unit::test]
    fn threshold_counts_only_visible_damage_across_rectangles() {
        let bounds = Rect::new(0, 0, 512, 512);
        let outside = Rect::new(512, 0, 512, 512);
        let top = Rect::new(-512, 0, 1024, 256);
        let bottom = Rect::new(0, 256, 512, 512);

        assert!(!large_damage([outside, top].into_iter(), bounds));
        assert!(large_damage([outside, top, bottom].into_iter(), bounds));
    }
}

#[cfg(feature = "unit-tests")]
mod cancellation;

#[cfg(feature = "unit-tests")]
mod orphans;
