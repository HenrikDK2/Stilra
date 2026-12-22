//! Starting copies: which commits copy off the loop, superseding, staging.

use super::*;

mod pixel_copy;
#[cfg(feature = "unit-tests")]
use pixel_copy::needs_full_copy;
#[cfg(feature = "unit-tests")]
mod recovery_tests;

impl State {
    /// Starts the off-loop copy of surface `index`'s pending shm commit when it is
    /// large and will apply to the texture; `plain` when the commit has no timing
    /// constraint and no tree. May add a superseded commit's damage to the pending one.
    pub(crate) fn start_shm_copy(&mut self, index: usize, plain: bool) -> Option<Ticket> {
        if !super::enabled() {
            return None;
        }

        let surface = &self.surfaces[index];
        // Not a `DirectPresent`: dropping the last one releases the buffer.
        let resource = surface.staged.buffer.as_set()?.clone();
        let buffer = resource.data::<Buffer>()?;
        let bounds = Rect::new(0, 0, buffer.w, buffer.h);

        if !surface.has_role() || self.retain_candidate(index) {
            return None;
        }

        if !self.shm_copy_gate(index, buffer) {
            return self.start_pixel_copy(index, buffer, plain);
        }

        if !large_damage(surface.damage.iter(), bounds) {
            return None;
        }

        // The GPU copies this commit from the client's pages: no CPU copy to move.
        if self.gpu_copy_expected(index, &resource, bounds) {
            return None;
        }

        let surface = &self.surfaces[index];
        let id = surface.id;
        // Finished copies leave the per-surface bound before it is checked.
        self.shm.copies.collect(self.render.gpu.as_mut());
        let surface = &self.surfaces[index];
        let copies = &mut self.shm.copies;
        let queued = copies.queued(id);
        let mut joined = Vec::new();

        if let Some(at) = queued {
            let old = &copies.records[at];
            // Nothing may wait between the two: it could hold the newer one back.
            let adjacent = surface
                .dma
                .tail_copy()
                .is_some_and(|tail| tail.id == old.id);

            if !(plain
                && old.plain
                && adjacent
                && old.pixel_size.is_none()
                && copies.cancel_queued(old.id))
            {
                // One queued already, and it must apply alone or just started.
                return None;
            }

            let old = &mut copies.records[at];
            old.superseded = true;
            self.trace.push(crate::trace::Event::Number(
                "shm-copy-superseded",
                id.into(),
            ));
            joined.push(old.ready.clone());
            joined.append(&mut old.joined);
            let regions = std::mem::take(&mut old.regions);
            let damage = std::mem::take(&mut old.damage);
            give_back(&mut self.render.gpu.as_mut(), id, regions);
            let surface = &mut self.surfaces[index];

            for rect in damage {
                surface.damage.add(rect);
            }
        } else if self.shm.copies.in_flight(id) > 1 {
            return None;
        }

        let damage = clipped(self.surfaces[index].damage.iter(), bounds);
        let ticket = self.submit_shm_copy(index, buffer, damage, plain, &mut joined);

        // Superseded commits whose damage this one now copies inline apply with it.
        joined.iter().for_each(|ready| ready.set(true));

        if ticket.is_some() {
            self.trace
                .push(crate::trace::Event::Number("shm-copy", id.into()));
        }

        self.trace_shm_copies();

        ticket
    }

    /// Copies whose commit went with a destroyed surface give their staging back.
    pub(crate) fn sweep_shm_copies(&mut self) {
        self.shm.copies.sweep(self.render.gpu.as_mut());
        self.trace_shm_copies();
    }

    /// Traces how many copies hold staging whenever that changes; flows check that it
    /// returns to zero.
    pub(crate) fn trace_shm_copies(&mut self) {
        let held = self.shm.copies.records.len();

        if held != self.shm.copies.reported {
            self.shm.copies.reported = held;
            self.trace
                .push(crate::trace::Event::Number("shm-copy-held", held as u64));
        }
    }

    fn submit_shm_copy(
        &mut self,
        index: usize,
        buffer: &Buffer,
        damage: Vec<Rect>,
        plain: bool,
        joined: &mut Vec<Rc<Cell<bool>>>,
    ) -> Option<Ticket> {
        let surface = &self.surfaces[index];
        let (id, bounds) = (surface.id, Rect::new(0, 0, buffer.w, buffer.h));
        let in_flight = self.shm.copies.in_flight(id);
        // One commit at a time diffs: a second copy in flight would diff against rows
        // the first has not applied yet.
        let diff = if in_flight == 0 {
            surface
                .image
                .upload
                .rows
                .request(&damage, bounds, buffer.offset)
        } else {
            None
        };
        // PERF: When a full-damage commit arrives while an earlier job for this
        // surface is already in flight and row-diffing is proven, avoid detaching
        // full-buffer staging or running a stale-epoch hash. The queued job
        // coalesces any further burst commits via `cancel_queued` and diffs once
        // inline against the fresh row table when it applies (`state/lazy.rs`).
        let coalesce_proven = should_coalesce_proven(
            in_flight,
            surface.image.upload.rows.proven(),
            &damage,
            bounds,
        );
        // A surface whose diff has paid reserves no staging: its changed bands are
        // small and copy when the commit applies. Should most rows change after all,
        // that one commit copies on the event loop.
        let hash_only = (diff.is_some() && surface.image.upload.rows.proven()) || coalesce_proven;
        let to_copy: &[Rect] = if hash_only { &[] } else { &damage };
        let bytes = to_copy.iter().map(rect_bytes).sum::<usize>();
        let copies = &mut self.shm.copies;
        let gpu = self.render.gpu.as_mut()?;

        if copies.bytes() + bytes > BYTES_LIMIT {
            return None;
        }

        let mut regions = Vec::with_capacity(to_copy.len());

        for &rect in to_copy {
            match gpu.commit_detach(id, rect_bytes(&rect)) {
                Ok(rows) => regions.push((rect, rows)),
                Err(_) => {
                    give_back(&mut Some(gpu), id, regions);
                    return None;
                }
            }
        }

        if copies.worker.is_none() {
            let worker = Background::with_jobs("shm-copy", run).ok()?;
            self.sync
                .poll
                .watch(worker.as_fd(), crate::handlers::linux_dmabuf::fence::TOKEN)
                .ok()?;
            copies.worker = Some(worker);
        }

        let parts = regions
            .iter_mut()
            .map(|(rect, rows)| {
                Some(Part {
                    source: buffer.offset + rect.y as usize * buffer.stride + rect.x as usize * 4,
                    row: rect.w as usize * 4,
                    target: rows.target()?,
                })
            })
            .collect::<Option<_>>()?;
        copies.next += 1;
        let state = Arc::new(AtomicU8::new(QUEUED));
        let ready = Rc::new(Cell::new(false));
        let job = Job {
            id: copies.next,
            surface: id,
            state: state.clone(),
            file: buffer.file.clone(),
            map: buffer.map.clone(),
            stride: buffer.stride,
            parts,
            pixel_job: None,
            diff,
        };

        copies.records.push(Record {
            id: copies.next,
            surface: id,
            state,
            ready: ready.clone(),
            joined: std::mem::take(joined),
            damage,
            regions,
            pixel_size: None,
            pixels: None,
            result: None,
            plain,
            superseded: false,
            diff: None,
        });
        copies.worker.as_ref()?.submit(job);

        Some(Ticket {
            id: copies.next,
            ready,
        })
    }
}

fn should_coalesce_proven(in_flight: usize, proven: bool, damage: &[Rect], bounds: Rect) -> bool {
    in_flight > 0
        && proven
        && damage == [bounds]
        && bounds.w.max(0) as usize * bounds.h.max(0) as usize * 4 >= super::THRESHOLD
}

#[cfg(feature = "unit-tests")]
mod burst_tests;
