//! Starting copies: superseding a queued one, reserving staging, handing jobs to the worker.

use super::*;
use crate::shm::rows::RowHistory;
use stilra_sys::event::Poll;

/// What stands in the way of a new copy of a surface.
pub enum Way {
    Free,
    /// A queued copy that must apply alone or just started, or two running ones.
    Blocked,
    /// A queued copy was cancelled for the new one, which must copy its `damage` too.
    Superseded {
        damage: Vec<Rect>,
        waiting: Waiting,
    },
}

/// Superseded commits that become ready with the copy that replaces theirs.
#[derive(Default)]
pub struct Waiting(Vec<Rc<Cell<bool>>>);

impl Waiting {
    /// Nothing copies for them any more: they apply with the commit that copies inline.
    pub fn release(self) {
        self.0.iter().for_each(|ready| ready.set(true));
    }
}

/// Where the worker's eventfd is watched.
pub struct Wake<'a> {
    pub poll: &'a Poll,
    pub token: u64,
}

/// A commit whose damaged rows the worker copies or compares.
pub struct RowCopy<'a> {
    pub surface: u32,
    pub buffer: &'a Buffer,
    /// Clipped to the buffer.
    pub damage: Vec<Rect>,
    /// No timing constraint and no subsurface tree.
    pub plain: bool,
    pub rows: &'a RowHistory,
    /// Never stage copied rows on the worker; only hash full-buffer damage.
    pub hash_only: bool,
}

impl<C: CopyPool> ShmCopies<C> {
    /// Clears the way for a copy of `surface`. Its queued copy is cancelled when both commits
    /// are plain and it belongs to `tail`, the surface's newest waiting commit: nothing may
    /// wait between the two, or it could hold the newer one back.
    pub fn make_way(
        &mut self,
        surface: u32,
        plain: bool,
        tail: Option<&Ticket>,
        canvas: Option<&mut C>,
    ) -> Way {
        let Some(at) = self.queued(surface) else {
            return if self.in_flight(surface) > 1 {
                Way::Blocked
            } else {
                Way::Free
            };
        };

        let old = &self.records[at];
        let adjacent = tail.is_some_and(|tail| tail.id == old.id);

        if !(plain
            && old.plain
            && adjacent
            && old.pixel_size.is_none()
            && self.cancel_queued(old.id))
        {
            return Way::Blocked;
        }

        let old = &mut self.records[at];
        old.superseded = true;
        let mut joined = vec![old.ready.clone()];
        joined.append(&mut old.joined);
        let regions = std::mem::take(&mut old.regions);
        let damage = std::mem::take(&mut old.damage);
        let mut canvas = canvas;
        give_back(&mut canvas, surface, regions);

        Way::Superseded {
            damage,
            waiting: Waiting(joined),
        }
    }

    /// Hands the rows of `copy` to the worker. The commits in `waiting` become ready with
    /// it; they stay there when nothing started.
    pub fn copy_rows(
        &mut self,
        copy: RowCopy<'_>,
        waiting: &mut Waiting,
        canvas: Option<&mut C>,
        wake: &Wake<'_>,
    ) -> Option<Ticket> {
        let RowCopy {
            surface,
            buffer,
            damage,
            plain,
            rows,
            hash_only: force_hash_only,
        } = copy;
        let bounds = Rect::new(0, 0, buffer.w, buffer.h);
        let in_flight = self.in_flight(surface);
        // One commit at a time diffs: a second copy in flight would diff against rows
        // the first has not applied yet.
        let diff = if in_flight == 0 {
            rows.request(&damage, bounds, buffer.offset)
        } else {
            None
        };
        // PERF: When a full-damage commit arrives while an earlier job for this
        // surface is already in flight and row-diffing is proven, avoid detaching
        // full-buffer staging or running a stale-epoch hash. The queued job
        // coalesces any further burst commits via `cancel_queued` and diffs once
        // inline against the fresh row table when it applies.
        let coalesce_proven = should_coalesce_proven(in_flight, rows.proven(), &damage, bounds);

        if force_hash_only && diff.is_none() && !coalesce_proven {
            return None;
        }

        // A surface whose diff has paid reserves no staging: its changed bands are
        // small and copy when the commit applies. Should most rows change after all,
        // that one commit copies on the event loop.
        let hash_only = force_hash_only || (diff.is_some() && rows.proven()) || coalesce_proven;
        let to_copy: &[Rect] = if hash_only { &[] } else { &damage };
        let mut regions = Vec::with_capacity(to_copy.len());

        if !to_copy.is_empty() {
            let bytes = to_copy.iter().map(damage::rect_bytes).sum::<usize>();
            let canvas = canvas?;

            if self.bytes() + bytes > BYTES_LIMIT {
                return None;
            }

            for &rect in to_copy {
                match canvas.commit_detach(surface, damage::rect_bytes(&rect)) {
                    Ok(rows) => regions.push((rect, rows)),
                    Err(_) => {
                        give_back(&mut Some(canvas), surface, regions);
                        return None;
                    }
                }
            }
        }

        self.ensure_worker(wake)?;

        let parts = regions
            .iter_mut()
            .map(|(rect, rows)| {
                Some(Part {
                    source: buffer.offset + rect.y as usize * buffer.stride + rect.x as usize * 4,
                    row: rect.w as usize * 4,
                    target: C::target(rows)?,
                })
            })
            .collect::<Option<_>>()?;
        let (mut job, ready) = self.job(surface, buffer);
        job.parts = parts;
        job.diff = diff;
        let mut record = Record::of(&job, ready, plain);
        record.joined = std::mem::take(&mut waiting.0);
        record.damage = damage;
        record.regions = regions;

        self.submit(job, record)
    }

    /// Hands a copy of the whole image into fresh storage to the worker.
    pub fn copy_image(
        &mut self,
        surface: u32,
        buffer: &Buffer,
        (width, height): (i32, i32),
        plain: bool,
        wake: &Wake<'_>,
    ) -> Option<Ticket> {
        let bytes = width as usize * height as usize * 4;

        if self.bytes() + bytes > BYTES_LIMIT {
            return None;
        }

        self.ensure_worker(wake)?;
        let (mut job, ready) = self.job(surface, buffer);
        job.pixel_job = Some(PixelJob {
            source: buffer.offset,
            row: width as usize * 4,
            pixels: PixelStorage::new(bytes),
        });
        let mut record = Record::of(&job, ready, plain);
        record.pixel_size = Some((width, height));

        self.submit(job, record)
    }

    fn ensure_worker(&mut self, wake: &Wake<'_>) -> Option<()> {
        if self.worker.is_none() {
            let worker = Background::with_jobs("shm-copy", run).ok()?;
            wake.poll.watch(worker.as_fd(), wake.token).ok()?;
            self.worker = Some(worker);
        }

        Some(())
    }

    /// The next job, of `surface`'s pending commit, without anything to do yet, and its
    /// ready flag.
    fn job(&mut self, surface: u32, buffer: &Buffer) -> (Job<C>, Rc<Cell<bool>>) {
        let Handles { state, ready } = self.handles.take(QUEUED);
        self.next += 1;

        let job = Job {
            id: self.next,
            surface,
            state,
            file: buffer.file.clone(),
            map: buffer.map.clone(),
            stride: buffer.stride,
            parts: Vec::new(),
            pixel_job: None,
            diff: None,
        };

        (job, ready)
    }

    pub(super) fn submit(&mut self, job: Job<C>, record: Record<C>) -> Option<Ticket> {
        let ticket = Ticket {
            id: job.id,
            ready: record.ready.clone(),
        };
        self.records.push(record);
        self.worker.as_ref()?.submit(job);

        Some(ticket)
    }
}

impl<C: CopyPool> Record<C> {
    /// The record of a queued `job` that copies nothing yet.
    pub(super) fn of(job: &Job<C>, ready: Rc<Cell<bool>>, plain: bool) -> Self {
        Self {
            id: job.id,
            surface: job.surface,
            map_ptr: Arc::as_ptr(&job.map) as usize,
            state: job.state.clone(),
            ready,
            joined: Vec::new(),
            damage: Vec::new(),
            regions: Vec::new(),
            pixel_size: None,
            pixels: None,
            result: None,
            plain,
            superseded: false,
            diff: None,
        }
    }
}

pub(super) fn give_back<C: CopyPool>(
    canvas: &mut Option<&mut C>,
    surface: u32,
    regions: Vec<(Rect, C::Rows)>,
) {
    if let Some(canvas) = canvas {
        for (_, rows) in regions {
            canvas.commit_return(surface, rows);
        }
    }
}

pub(super) fn should_coalesce_proven(
    in_flight: usize,
    proven: bool,
    damage: &[Rect],
    bounds: Rect,
) -> bool {
    in_flight > 0
        && proven
        && damage == [bounds]
        && bounds.w.max(0) as usize * bounds.h.max(0) as usize * 4 >= THRESHOLD
}
