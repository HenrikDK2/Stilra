//! Starting copies: which commits copy off the loop, superseding, staging.

use super::*;

#[cfg(feature = "unit-tests")]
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
        let in_flight = self.shm_copies.in_flight(id);
        // One commit at a time diffs: a second copy in flight would diff against rows
        // the first has not applied yet.
        let diff = if in_flight == 0 {
            surface.rows.request(&damage, bounds, buffer.offset)
        } else {
            None
        };
        // PERF: When a full-damage commit arrives while an earlier job for this
        // surface is already in flight and row-diffing is proven, avoid detaching
        // full-buffer staging or running a stale-epoch hash. The queued job
        // coalesces any further burst commits via `cancel_queued` and diffs once
        // inline against the fresh row table when it applies (`state/lazy.rs`).
        let coalesce_proven =
            should_coalesce_proven(in_flight, surface.rows.proven(), &damage, bounds);
        // A surface whose diff has paid reserves no staging: its changed bands are
        // small and copy when the commit applies. Should most rows change after all,
        // that one commit copies on the event loop.
        let hash_only = (diff.is_some() && surface.rows.proven()) || coalesce_proven;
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

fn should_coalesce_proven(in_flight: usize, proven: bool, damage: &[Rect], bounds: Rect) -> bool {
    in_flight > 0
        && proven
        && damage == [bounds]
        && bounds.w.max(0) as usize * bounds.h.max(0) as usize * 4 >= super::THRESHOLD
}

#[cfg(feature = "unit-tests")]
mod burst_tests {
    use super::*;
    use std::os::unix::fs::FileExt;
    use std::rc::Rc;
    use std::sync::atomic::AtomicUsize;
    use std::sync::{Mutex, OnceLock};
    use stilra_sys_vulkan::vk::{Area, Canvas, Device, QuadPipelines};

    static GATE_PURE: Mutex<()> = Mutex::new(());
    static POPPED_PURE: OnceLock<()> = OnceLock::new();
    static EXECUTED: AtomicUsize = AtomicUsize::new(0);

    fn blocked_pure(job: Job) -> Done {
        let _ = POPPED_PURE.set(());
        let _guard = GATE_PURE.lock().unwrap_or_else(|error| error.into_inner());
        EXECUTED.fetch_add(1, Ordering::Relaxed);
        run(job)
    }

    static GATE: Mutex<()> = Mutex::new(());
    static POPPED: OnceLock<()> = OnceLock::new();

    fn blocked(job: Job) -> Done {
        let _ = POPPED.set(());
        let _guard = GATE.lock().unwrap_or_else(|error| error.into_inner());
        run(job)
    }

    #[stilra_unit::test]
    fn burst_coalescing_predicate_and_queue_skip_intermediate_commits_without_gpu() {
        let full = Rect::new(0, 0, 512, 512);
        let partial = Rect::new(0, 0, 64, 64);
        assert!(should_coalesce_proven(1, true, &[full], full));
        assert!(!should_coalesce_proven(0, true, &[full], full));
        assert!(!should_coalesce_proven(1, false, &[full], full));
        assert!(!should_coalesce_proven(1, true, &[partial], full));
        assert!(!should_coalesce_proven(1, true, &[partial], partial));

        let file = Arc::new(stilra_sys::memory::anonymous_file().unwrap());
        file.set_len(4096).unwrap();
        let map = Arc::new(Mapping::lazy(file.clone(), 4096).unwrap());
        let make_job = |id: u64| Job {
            id,
            surface: 7,
            state: Arc::new(AtomicU8::new(QUEUED)),
            file: file.clone(),
            map: map.clone(),
            stride: 64,
            parts: Vec::new(),
            pixel_job: None,
            diff: None,
        };
        let push = |copies: &mut ShmCopies, job: Job, joined: Vec<Rc<Cell<bool>>>| {
            let ready = Rc::new(Cell::new(false));
            let ticket = Ticket {
                id: job.id,
                ready: ready.clone(),
            };
            copies.records.push(Record {
                id: job.id,
                surface: job.surface,
                state: job.state.clone(),
                ready,
                joined,
                damage: vec![full],
                regions: Vec::new(),
                pixel_size: None,
                pixels: None,
                result: None,
                plain: true,
                superseded: false,
                diff: None,
            });
            copies.worker.as_ref().unwrap().submit(job);
            ticket
        };

        EXECUTED.store(0, Ordering::Relaxed);
        let mut copies = ShmCopies::default();
        copies.worker = Some(Background::with_jobs("burst-coalesce", blocked_pure).unwrap());
        let gate = GATE_PURE.lock().unwrap();
        let t1 = push(&mut copies, make_job(1), Vec::new());
        POPPED_PURE.wait();

        // Commits 2, 3, 4 arrive in a burst while commit 1 is running: 2 and 3 are
        // cancelled and superseded so only commit 1 and commit 4 execute on the worker.
        let t2 = push(&mut copies, make_job(2), Vec::new());
        assert!(copies.cancel_queued(t2.id));
        let mut joined = Vec::new();
        {
            let r2 = copies.records.iter_mut().find(|r| r.id == t2.id).unwrap();
            r2.superseded = true;
            joined.push(r2.ready.clone());
        }
        let t3 = push(&mut copies, make_job(3), joined);
        assert!(copies.cancel_queued(t3.id));
        let mut joined = Vec::new();
        {
            let r3 = copies.records.iter_mut().find(|r| r.id == t3.id).unwrap();
            r3.superseded = true;
            joined.push(r3.ready.clone());
            joined.append(&mut r3.joined);
        }
        let t4 = push(&mut copies, make_job(4), joined);

        drop(gate);
        while copies.in_flight(7) > 0 {
            let fd = copies.worker.as_ref().unwrap().as_fd();
            assert!(
                stilra_sys::event::wait_readable(fd, std::time::Duration::from_secs(5)).unwrap()
            );
            copies.collect(None);
        }

        assert_eq!(
            EXECUTED.load(Ordering::Relaxed),
            2,
            "only initial and final burst commits should run on the worker"
        );
        assert!(t1.ready() && t2.ready() && t3.ready() && t4.ready());
        assert!(matches!(copies.take(&t2), Prepared::Superseded));
        assert!(matches!(copies.take(&t3), Prepared::Superseded));
        assert!(matches!(
            copies.take(&t4),
            Prepared::Copied {
                regions,
                diff: None,
                ..
            } if regions.is_empty()
        ));
        let _ = copies.take(&t1);
    }

    #[stilra_unit::test]
    fn proven_burst_commits_coalesce_without_staging_or_discarding_row_hashes() {
        let Ok(device) = Device::open(0) else {
            eprintln!("skipped: no Vulkan device");
            return;
        };
        const W: i32 = 512;
        const H: i32 = 512;
        let bounds = Rect::new(0, 0, W, H);
        let bytes = W as usize * H as usize * 4;
        assert!(bytes >= super::super::THRESHOLD);

        let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
        let mut canvas = Canvas::new(graphics, W as u32, H as u32).unwrap();
        let (display, mut state, _client) = crate::backend::kms::cursor_state();
        let id = state.surfaces[1].id;
        let client = state.surfaces[1].obj.client().unwrap();
        let buffer = Buffer::test_shm(&client, W, H);
        let initial = vec![11u8; bytes];
        buffer.file.write_all_at(&initial, 0).unwrap();

        let mut uploads = canvas.uploads().unwrap();
        uploads.texture(id, W as u32, H as u32, false).unwrap();
        uploads
            .write(
                id,
                Area {
                    x: 0,
                    y: 0,
                    width: W as u32,
                    height: H as u32,
                },
                &initial,
                &[],
            )
            .unwrap();
        drop(uploads.paint().submit().unwrap());
        canvas.reap_completed().unwrap();
        state.render.gpu = Some(crate::gpu::Renderer::new(wm_gpu::Renderer::new(canvas)));
        state.shm_copies.worker = Some(Background::with_jobs("burst-test", blocked).unwrap());

        let surface = &mut state.surfaces[1];
        surface.set_shm_image(bounds, &buffer);
        surface.mapped = true;
        surface.lazy = true;
        // Seed proven row-hash baseline (`score > 0` with complete hashes).
        let baseline = diff::diff(&buffer.map, 0, buffer.stride, bounds, &[], 0).unwrap();
        surface.rows.seed(baseline.hashes.clone());
        surface.rows.compared_pixels(true);
        assert!(surface.rows.proven());

        let gate = GATE.lock().unwrap();
        let mut joined = Vec::new();
        // Job #1: running hash-only job.
        let t1 = state
            .submit_shm_copy(1, &buffer, vec![bounds], true, &mut joined)
            .unwrap();
        POPPED.wait();
        assert_eq!(state.shm_copies.in_flight(id), 1);

        // Job #2: arrives while Job #1 is running -> must coalesce without detaching staging.
        let t2 = state
            .submit_shm_copy(1, &buffer, vec![bounds], true, &mut joined)
            .unwrap();
        assert_eq!(state.shm_copies.in_flight(id), 2);
        assert_eq!(
            state.shm_copies.bytes(),
            0,
            "proven burst commit must not detach 44 MiB staging"
        );

        // Job #3 cancels queued Job #2 so intermediate commits never hash/copy.
        assert!(state.shm_copies.cancel_queued(t2.id));
        let rec2 = state
            .shm_copies
            .records
            .iter_mut()
            .find(|r| r.id == t2.id)
            .unwrap();
        rec2.superseded = true;
        joined.push(rec2.ready.clone());
        let t3 = state
            .submit_shm_copy(1, &buffer, vec![bounds], true, &mut joined)
            .unwrap();
        assert_eq!(state.shm_copies.in_flight(id), 2);
        assert_eq!(state.shm_copies.bytes(), 0);

        drop(gate);
        while state.shm_copies.in_flight(id) > 0 {
            let fd = state.shm_copies.worker.as_ref().unwrap().as_fd();
            assert!(
                stilra_sys::event::wait_readable(fd, std::time::Duration::from_secs(5)).unwrap()
            );
            state.shm_copies.collect(state.render.gpu.as_mut());
        }
        assert!(t1.ready() && t2.ready() && t3.ready());

        // Apply Job #1, then superseded Job #2, then coalesced Job #3.
        let res = client
            .create_resource::<wayland_server::protocol::wl_buffer::WlBuffer, _, State>(
                &display.handle(),
                1,
                buffer,
            )
            .unwrap();
        let buffer = res.data::<Buffer>().unwrap();

        state.surfaces[1].damage.clear();
        state.surfaces[1].damage.add(bounds);
        state.applying_copy = Some((id, t1));
        assert!(state.commit_lazily(1, buffer, bounds));
        assert!(state.surfaces[1].damage.is_empty());

        state.surfaces[1].damage.clear();
        state.surfaces[1].damage.add(bounds);
        state.applying_copy = Some((id, t2));
        assert!(state.commit_lazily(1, buffer, bounds));

        // Mutate one row before Job #3 applies to prove real pixel changes are never dropped.
        let changed_row = 17usize;
        buffer
            .file
            .write_all_at(
                &vec![99u8; W as usize * 4],
                (changed_row * buffer.stride) as u64,
            )
            .unwrap();
        state.surfaces[1].damage.clear();
        state.surfaces[1].damage.add(bounds);
        state.applying_copy = Some((id, t3));
        assert!(state.commit_lazily(1, buffer, bounds));
        assert!(state.surfaces[1].rows.proven());
        assert_eq!(
            state.surfaces[1].damage.iter().collect::<Vec<_>>(),
            vec![Rect::new(0, changed_row as i32, W, 1)]
        );
    }
}
