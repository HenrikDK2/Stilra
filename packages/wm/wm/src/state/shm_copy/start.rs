//! Starting copies: which commits copy off the loop, superseding, staging.

use super::*;

#[cfg(test)]
mod recovery_tests;

// begin_scaled_import restores the original buffer before import_shm_image
// decides whether to take fresh pixels. Compare against that same geometry,
// even for CPU crops whose displayed image is smaller than the buffer.
fn needs_full_copy(surface: &crate::state::Surface, buffer: &Buffer, size: (i32, i32)) -> bool {
    let current = surface
        .scaling
        .other
        .as_deref()
        .map_or((surface.image_w, surface.image_h), |image| {
            (image.width, image.height)
        });
    !surface.mapped
        || size != current
        || buffer.alpha != surface.alpha
        || surface.ten_bit
        || surface.pixels_lost
}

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
        let resource = surface.pending.as_set()?.clone();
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
        self.shm_copies.collect(self.render.gpu.as_mut());
        let surface = &self.surfaces[index];
        let copies = &mut self.shm_copies;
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
        } else if self.shm_copies.in_flight(id) > 1 {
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

    /// Off-loop full-image copy into fresh `PixelStorage` for large resize/initial commits.
    fn start_pixel_copy(&mut self, index: usize, buffer: &Buffer, plain: bool) -> Option<Ticket> {
        if buffer.ten_bit || self.render.gpu.is_none() {
            return None;
        }

        let surface = &self.surfaces[index];
        let resample = surface
            .scaling
            .pending
            .place((buffer.w, buffer.h), surface.scale)
            .is_ok_and(|placement| !placement.is_identity((buffer.w, buffer.h)));
        let (max_w, max_h) = if resample {
            (
                crate::state::scaled::MAX_SIDE,
                crate::state::scaled::MAX_SIDE,
            )
        } else {
            (self.w, self.h)
        };
        let (width, height) = (buffer.w.min(max_w), buffer.h.min(max_h));

        if width <= 0 || height <= 0 {
            return None;
        }

        let bytes = width as usize * height as usize * 4;

        if bytes < super::THRESHOLD {
            return None;
        }

        if !needs_full_copy(surface, buffer, (width, height)) {
            return None;
        }

        let id = surface.id;
        self.shm_copies.collect(self.render.gpu.as_mut());

        if self.shm_copies.in_flight(id) > 0 {
            return None;
        }

        self.submit_pixel_copy(id, buffer, (width, height), plain)
    }

    fn submit_pixel_copy(
        &mut self,
        id: u32,
        buffer: &Buffer,
        (width, height): (i32, i32),
        plain: bool,
    ) -> Option<Ticket> {
        let bytes = width as usize * height as usize * 4;

        if self.shm_copies.bytes() + bytes > BYTES_LIMIT {
            return None;
        }

        let copies = &mut self.shm_copies;

        if copies.worker.is_none() {
            let worker = Background::with_jobs("shm-copy", run).ok()?;
            self.dma_poll
                .watch(worker.as_fd(), crate::handlers::linux_dmabuf::fence::TOKEN)
                .ok()?;
            copies.worker = Some(worker);
        }

        let pixels = PixelStorage::new(bytes);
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
            parts: Vec::new(),
            pixel_job: Some(PixelJob {
                source: buffer.offset,
                row: width as usize * 4,
                pixels,
            }),
            diff: None,
        };

        copies.records.push(Record {
            id: copies.next,
            surface: id,
            state,
            ready: ready.clone(),
            joined: Vec::new(),
            damage: Vec::new(),
            regions: Vec::new(),
            pixel_size: Some((width, height)),
            pixels: None,
            result: None,
            plain,
            superseded: false,
            diff: None,
        });
        let ticket_id = copies.next;
        copies.worker.as_ref()?.submit(job);

        self.trace
            .push(crate::trace::Event::Number("shm-copy", id.into()));
        self.trace_shm_copies();

        Some(Ticket {
            id: ticket_id,
            ready,
        })
    }

    /// Copies whose commit went with a destroyed surface give their staging back.
    pub(crate) fn sweep_shm_copies(&mut self) {
        self.shm_copies.sweep(self.render.gpu.as_mut());
        self.trace_shm_copies();
    }

    /// Traces how many copies hold staging whenever that changes; flows check that it
    /// returns to zero.
    pub(crate) fn trace_shm_copies(&mut self) {
        let held = self.shm_copies.records.len();

        if held != self.shm_copies.reported {
            self.shm_copies.reported = held;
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
        // One commit at a time diffs: a second copy in flight would diff against rows
        // the first has not applied yet.
        let diff = (surface.diffs_rows(&damage, bounds) && self.shm_copies.in_flight(id) == 0)
            .then(|| diff::Request {
                rect: bounds,
                source: buffer.offset,
                previous: surface.row_hashes.clone(),
                epoch: surface.row_epoch,
            });
        // A surface whose diff has paid reserves no staging: its changed bands are
        // small and copy when the commit applies. Should most rows change after all,
        // that one commit copies on the event loop.
        let hash_only = diff.is_some() && surface.diff_proven();
        let to_copy: &[Rect] = if hash_only { &[] } else { &damage };
        let bytes = to_copy.iter().map(rect_bytes).sum::<usize>();
        let copies = &mut self.shm_copies;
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
            self.dma_poll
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
