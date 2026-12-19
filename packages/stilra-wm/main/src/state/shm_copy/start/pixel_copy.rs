use super::super::*;

// begin_scaled_import restores the original buffer before import_shm_image
// decides whether to take fresh pixels. Compare against that same geometry,
// even for CPU crops whose displayed image is smaller than the buffer.
pub(super) fn needs_full_copy(
    surface: &crate::state::Surface,
    buffer: &Buffer,
    size: (i32, i32),
) -> bool {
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
    /// Off-loop full-image copy into fresh `PixelStorage` for large resize/initial commits.
    pub(super) fn start_pixel_copy(
        &mut self,
        index: usize,
        buffer: &Buffer,
        plain: bool,
    ) -> Option<Ticket> {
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

        if bytes < super::super::THRESHOLD {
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

    pub(super) fn submit_pixel_copy(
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
}
