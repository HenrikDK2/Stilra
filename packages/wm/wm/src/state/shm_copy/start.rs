//! Starting copies: which commits copy off the loop, superseding, staging.

use super::*;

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

        if !surface.has_role()
            || rect_bytes(&clipped(surface.damage.iter(), bounds)) < THRESHOLD
            || self.retain_candidate(index)
            || !self.shm_copy_gate(index, buffer)
        {
            return None;
        }

        let id = surface.id;
        // Finished copies leave the per-surface bound before it is checked.
        self.shm_copies.collect(self.gpu.as_mut());
        let surface = &self.surfaces[index];
        let copies = &mut self.shm_copies;
        let queued = copies.queued(id);
        let mut joined = Vec::new();

        if let Some(at) = queued {
            let old = &mut copies.records[at];
            // Nothing may wait between the two: it could hold the newer one back.
            let adjacent = surface
                .dma
                .tail_copy()
                .is_some_and(|tail| tail.id == old.id);

            if !(plain && old.plain && adjacent && cancel(&old.state)) {
                // One queued already, and it must apply alone or just started.
                return None;
            }

            old.superseded = true;
            self.trace.push(crate::trace::Event::Number(
                "shm-copy-superseded",
                id.into(),
            ));
            joined.push(old.ready.clone());
            joined.append(&mut old.joined);
            let regions = std::mem::take(&mut old.regions);
            let damage = std::mem::take(&mut old.damage);
            give_back(&mut self.gpu.as_mut(), id, regions);
            let surface = &mut self.surfaces[index];

            for rect in damage {
                surface.damage.add(rect);
            }
        } else if self.shm_copies.in_flight(id) > 1 {
            return None;
        }

        let damage = clipped(self.surfaces[index].damage.iter(), bounds);
        let ticket = self.submit_shm_copy(id, buffer, damage, plain, &mut joined);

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
        self.shm_copies.sweep(self.gpu.as_mut());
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
        id: u32,
        buffer: &Buffer,
        damage: Vec<Rect>,
        plain: bool,
        joined: &mut Vec<Rc<Cell<bool>>>,
    ) -> Option<Ticket> {
        let bytes = rect_bytes(&damage);
        let copies = &mut self.shm_copies;
        let gpu = self.gpu.as_mut()?;

        if copies.bytes() + bytes > BYTES_LIMIT {
            return None;
        }

        let mut regions = Vec::with_capacity(damage.len());

        for &rect in &damage {
            match gpu.commit_detach(id, rect.w as usize * rect.h as usize * 4) {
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
        };

        copies.records.push(Record {
            id: copies.next,
            surface: id,
            state,
            ready: ready.clone(),
            joined: std::mem::take(joined),
            damage,
            regions,
            result: None,
            plain,
            superseded: false,
        });
        copies.worker.as_ref()?.submit(job);

        Some(Ticket {
            id: copies.next,
            ready,
        })
    }
}
