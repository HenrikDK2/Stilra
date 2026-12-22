//! Large shm commits copied into upload staging, or into a fresh image, on a worker thread.
//!
//! The root starts a copy when a commit arrives and holds the commit back until its
//! [`Ticket`] is ready: the worker's eventfd wakes the loop. The commit then takes the copied
//! rows ([`ShmCopies::take`]), and the client's buffer is released after the copy.
//!
//! A surface has at most one copy running and one queued. A newer commit cancels the
//! queued copy and takes over its damage ([`ShmCopies::make_way`]); the superseded commit
//! becomes ready with the newer one. Staging held by copies is bounded by `BYTES_LIMIT`.
//!
//! On by default; `STILRA_SHM_COPY_THREAD=0` (read once) turns it off. The worker runs at the
//! default `SCHED_OTHER` priority, so a CPU-bound build cannot starve window updates
//! more than any other normal thread.

use super::rows::{self, RowDiff};
use super::{Buffer, packed};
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
use stilra_sys_vulkan::vk::{Canvas, DetachedRows, RowsTarget};
use wm_core::{layout::Rect, pixels::PixelStorage};

mod run;
mod start;

#[cfg(not(any(test, feature = "testing")))]
use run::run;
#[cfg(any(test, feature = "testing"))]
pub use run::run;
pub use start::{RowCopy, Waiting, Wake, Way};

/// Commits whose damage copies at least this many bytes copy off the event loop.
pub const THRESHOLD: usize = 1 << 20;
/// Staging all unapplied copies may hold.
const BYTES_LIMIT: usize = 256 << 20;

/// Whether the off-loop copy is on: always, unless `STILRA_SHM_COPY_THREAD=0`.
pub fn enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

    *ENABLED.get_or_init(|| std::env::var_os("STILRA_SHM_COPY_THREAD").is_none_or(|v| v != "0"))
}

const QUEUED: u8 = 0;
const RUNNING: u8 = 1;
const CANCELLED: u8 = 2;

/// A deferred commit's hold on its copy: ready once its rows, or those of the commit
/// that superseded it, are in staging.
pub struct Ticket {
    id: u64,
    ready: Rc<Cell<bool>>,
}

impl Ticket {
    pub fn ready(&self) -> bool {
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

/// One copy for the worker.
pub struct Job {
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
    diff: Option<rows::Request>,
}

/// What the worker reports back.
pub struct Done {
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
pub enum Prepared {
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
pub struct ShmCopies {
    worker: Option<Background<Done, Job>>,
    records: Vec<Record>,
    finished: Vec<Done>,
    next: u64,
    /// Record count last returned by [`ShmCopies::held_changed`].
    reported: usize,
}

#[cfg(any(test, feature = "testing"))]
impl ShmCopies {
    /// A worker whose jobs go through `work`, which holds them up before it calls [`run`].
    pub fn work_with(&mut self, name: &'static str, work: fn(Job) -> Done) {
        self.worker = Some(Background::with_jobs(name, work).expect("copy worker"));
    }

    /// Waits until the worker reports and collects what it finished.
    pub fn wait(&mut self, canvas: Option<&mut Canvas>) {
        let worker = self.worker.as_ref().expect("a copy started");
        let timeout = std::time::Duration::from_secs(5);
        assert!(stilra_sys::event::wait_readable(worker.as_fd(), timeout).expect("poll"));
        self.collect(canvas);
    }

    /// Staging and image bytes all copies hold.
    pub fn staging_bytes(&self) -> usize {
        self.bytes()
    }

    /// Whether the worker could not read the pixels of `ticket`'s copy.
    pub fn failed(&self, ticket: &Ticket) -> bool {
        let mut records = self.records.iter();
        records.any(|r| r.id == ticket.id && r.result == Some(false))
    }

    /// Copies that were not taken or swept.
    pub fn held(&self) -> usize {
        self.records.len()
    }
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
    pub fn in_flight(&self, id: u32) -> usize {
        let records = self.records.iter();
        records.filter(|r| r.surface == id && r.in_flight()).count()
    }

    /// Whether any background SHM copy is still queued or running.
    #[cfg(any(test, feature = "testing"))]
    pub fn any_in_flight(&self) -> bool {
        self.records.iter().any(Record::in_flight)
    }

    fn bytes(&self) -> usize {
        self.records.iter().map(Record::bytes).sum()
    }

    /// How many copies hold staging, when that changed since the last call.
    pub fn held_changed(&mut self) -> Option<usize> {
        let held = self.records.len();

        (std::mem::replace(&mut self.reported, held) != held).then_some(held)
    }

    /// Collects finished copies and frees the staging of copies whose commit is gone.
    pub fn collect(&mut self, canvas: Option<&mut Canvas>) {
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

        self.sweep(canvas);
    }

    /// Withdraws abandoned queued jobs; a job already taken by the worker keeps
    /// its destinations until completion. Joined commits can still need its result.
    pub fn sweep(&mut self, mut canvas: Option<&mut Canvas>) {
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
            give_back(&mut canvas, record.surface, record.regions);
        }
    }

    /// Hands the commit holding `ticket` its copy; `Inline` when it has none.
    pub fn take(&mut self, ticket: &Ticket) -> Prepared {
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
    pub fn forget(&mut self, ticket: &Ticket, canvas: Option<&mut Canvas>) {
        let surface = self.records.iter().find(|r| r.id == ticket.id);
        let surface = surface.map_or(0, |r| r.surface);
        let mut canvas = canvas;

        match self.take(ticket) {
            Prepared::Copied { regions, .. }
            | Prepared::Hashed { regions, .. }
            | Prepared::Inline(regions) => {
                give_back(&mut canvas, surface, regions);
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

fn give_back(canvas: &mut Option<&mut Canvas>, surface: u32, regions: Vec<(Rect, DetachedRows)>) {
    if let Some(canvas) = canvas {
        for (_, rows) in regions {
            canvas.commit_return(surface, rows);
        }
    }
}

/// Damage of `damage` inside `bounds`, as an inline copy takes it.
pub fn clipped(damage: impl Iterator<Item = Rect>, bounds: Rect) -> Vec<Rect> {
    clipped_rects(damage, bounds).collect()
}

pub fn clipped_rects(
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
pub fn large_damage(damage: impl Iterator<Item = Rect>, bounds: Rect) -> bool {
    let mut bytes = 0;
    clipped_rects(damage, bounds).any(|rect| {
        bytes += rect_bytes(&rect);
        bytes >= THRESHOLD
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threshold_counts_only_visible_damage_across_rectangles() {
        let bounds = Rect::new(0, 0, 512, 512);
        let outside = Rect::new(512, 0, 512, 512);
        let top = Rect::new(-512, 0, 1024, 256);
        let bottom = Rect::new(0, 256, 512, 512);

        assert!(!large_damage([outside, top].into_iter(), bounds));
        assert!(large_damage([outside, top, bottom].into_iter(), bounds));
    }
}

#[cfg(test)]
mod burst;
#[cfg(test)]
mod cancellation;
#[cfg(test)]
mod orphans;
#[cfg(test)]
mod recovery;
