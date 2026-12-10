mod audit;
mod banner;
mod callbacks;
mod capture;
pub(crate) use capture::CAPTURE;
mod coalesce;
mod color;
mod compose;
mod cursor;
mod damage;
mod display;
pub(crate) mod dmabuf;
mod effects;
mod ghost;
mod hdr;
mod kms;
mod lazy;
pub mod lost;
mod memory;
mod occlusion;
mod offscreen;
mod options;
mod overview;
mod pinned;
mod profile_jobs;
mod profile_probe;
mod propagation;
mod scene;
mod shm_holds;
mod shm_import;
mod staging;
mod underlay;
use crate::{render::Damage, state::State, trace::Event};
pub(crate) use shm_holds::TOKEN as SHM_HOLD;
pub(crate) use staging::STAGING_IDLE;

pub use options::Selection;
use std::collections::HashMap;
use std::io::Result;
use std::os::fd::{AsFd, OwnedFd};
use stilra_sys::{event::Poll, vk::Canvas};
use wm_core::layout::Rect;

pub const COMPLETE: u64 = 1 << 60;

pub struct Renderer {
    canvas: Canvas,
    damage: HashMap<u32, ((i32, i32), Damage)>,
    pending: Option<OwnedFd>,
    capture: capture::Readback,
    staging: staging::StagingIdle,
    software: bool,
    completed_callbacks: bool,
    propagation: propagation::Propagation,
    caches: effects::BlurCaches,
    overview: overview::Chrome,
    /// Scratch list of merged damage rects, reused across frames.
    merged: Vec<Rect>,
    imports: dmabuf::Imports,
    /// How shm commits reach textures, decided once for this device.
    shm_import: shm_import::ShmImport,
    /// Client buffers held for a GPU copy, and their imports.
    shm_holds: shm_holds::Holds,
    native: hdr::NativeImages,
    cursor: cursor::Sprite,
    banner: banner::Texture,
    color: color::Textures,
    /// Start of the measured frame in flight, for its GPU-inclusive compose time.
    measured_ns: Option<u64>,
    profile_fence: Option<stilra_trace::profile::Span>,
    profile_frame: Option<u64>,
    profile_job: Option<profile_jobs::Job>,
    profile_heap_sample: Option<u64>,
    profile_deep: Option<profile_jobs::Deep>,
    profile_probe: Option<std::path::PathBuf>,
    trace_stages: bool,
}

impl Renderer {
    /// The renderer's Vulkan device, shared with the dma-buf copier.
    pub(crate) fn device(&self) -> &std::rc::Rc<stilra_sys::vk::Device> {
        self.canvas.device()
    }

    fn new(canvas: Canvas) -> Self {
        let shm_import = shm_import::ShmImport::probe(&canvas);

        Self {
            canvas,
            damage: HashMap::new(),
            pending: None,
            capture: capture::Readback::default(),
            staging: staging::StagingIdle::default(),
            software: true,
            completed_callbacks: false,
            propagation: propagation::Propagation::default(),
            caches: effects::BlurCaches::default(),
            overview: overview::Chrome::default(),
            merged: Vec::new(),
            imports: dmabuf::Imports::default(),
            shm_import,
            shm_holds: shm_holds::Holds::default(),
            native: hdr::NativeImages::default(),
            cursor: cursor::Sprite::default(),
            banner: banner::Texture::default(),
            color: color::Textures::default(),
            measured_ns: None,
            profile_fence: None,
            profile_frame: None,
            profile_job: None,
            profile_heap_sample: None,
            profile_deep: (std::env::var("STILRA_PROFILE_GPU").as_deref() == Ok("1"))
                .then_some(profile_jobs::Deep),
            profile_probe: None,
            trace_stages: std::env::var_os("WM_BENCH_COMPOSE_STAGES").is_some(),
        }
    }

    /// `udmabuf-buffer`, or `copy (<reason>)` when shm commits copy on the CPU.
    pub(crate) fn shm_import_report(&self) -> String {
        self.shm_import.report()
    }

    pub fn forget(&mut self, id: u32) {
        self.damage.remove(&id);
        self.drop_shm_hold(id);
        self.canvas.commit_discard(id);
        self.imports.forget(id);
    }

    /// Replaces the output damage with fewer, larger rects: the frame then
    /// records a few draws per surface instead of a few per damaged line.
    /// Grown damage repaints unchanged pixels identically, and effects
    /// refilter stale cells under it before painting.
    fn merge_dirty(&mut self, state: &mut State) {
        let _damage = stilra_trace::profile::span!("damage");
        self.capture.record(state);
        scene::erase_indicator(state);
        state.gpu_repair_damage();
        coalesce::coalesce(state.dirty.iter(), coalesce::PAINT, &mut self.merged);
        state.dirty.clear();

        for &rect in &self.merged {
            state.dirty.add(rect);
        }
    }
}

impl State {
    pub fn gpu_busy(&self) -> bool {
        self.gpu.as_ref().is_some_and(|gpu| gpu.pending.is_some())
    }

    pub fn gpu_complete(&mut self, poll: &Poll, refresh: u32) -> Result<()> {
        if let Some(fd) = self.gpu.as_mut().and_then(|gpu| gpu.pending.take()) {
            poll.unwatch(fd.as_fd())?;
            let gpu = self.gpu.as_mut().unwrap();
            drop(gpu.profile_fence.take());
            gpu.job_fence_wake(fd.as_fd());

            // A signalled fence does not say the frame finished: ask the device.
            if let Err(cause) = gpu
                .canvas
                .reap_completed()
                .and_then(|_| lost::check(lost::Point::Fence))
            {
                let mut gpu = self.gpu.take().unwrap();
                gpu.pending = Some(fd);
                self.gpu_lost(gpu, cause, poll);

                return Ok(());
            }

            self.finish_gpu_capture()?;

            if !self.fake_kms_clock {
                self.finish_dma_release();
                let ready = callbacks::complete(self, Some(refresh));
                self.gpu.as_mut().unwrap().completed_callbacks = ready;
            }

            let gpu = self.gpu.as_mut().unwrap();
            gpu.publish_gpu_profile();

            if let Some(start) = gpu.measured_ns.take() {
                // Recording, submission and GPU execution until the fence wakes the loop.
                let elapsed = stilra_sys::time::monotonic_ns() - start;
                self.trace.push(Event::Number("gpu-compose-ns", elapsed));
            }

            self.seq += 1;
            self.trace_frame(None, self.seq, self.fake_kms_clock);

            let follows = !self.dirty.is_empty();
            let gpu = self.gpu.as_mut().unwrap();

            if let Err(cause) = gpu.staging.completed(poll, follows) {
                let gpu = self.gpu.take().unwrap();
                self.gpu_lost(gpu, cause, poll);
            }
        }

        Ok(())
    }

    pub fn headless_compose(&mut self, poll: &Poll, measure: bool) -> Result<()> {
        self.note_headless_cursor();

        let Some(pending) = self.gpu.as_ref().map(|gpu| gpu.pending.is_some()) else {
            // The software dump blends the pointer; a move needs a fresh frame.
            let at = (crate::backend::headless::frames_cursor() && self.output_color.is_some())
                .then(|| {
                    let (x, y) = self.hover.position;
                    wm_core::layout::Rect::new(x as i32, y as i32, 1, 1)
                });

            if at != self.cursor.pass {
                self.cursor.pass = at;
                self.dirty.add(wm_core::layout::Rect::new(0, 0, 1, 1));
            }

            self.note_compose_damage();

            crate::backend::headless::compose(self, measure);
            return Ok(());
        };

        if let Some(mut gpu) = self.gpu.take() {
            let drawn = crate::backend::headless::frames_cursor() && self.output_color.is_some();
            gpu.cursor.sync(self, drawn);
            display::damage(self);
            self.gpu = Some(gpu);
        }

        let compose_now = !pending && !self.dirty.is_empty();

        if compose_now {
            // Held client buffers have no texture contents until restored. Prepare
            // while the GPU is still attached: with it taken, the software-only
            // first-buffer shortcut would move held buffers out of reach of
            // texture uploads.
            self.prepare_present();
        }

        let mut gpu = self.gpu.take().unwrap();
        gpu.imports.begin_compose(&mut self.trace);

        if gpu.imports.lost {
            return self.gpu_lost_compose(gpu, lost::import_error(), poll, measure);
        }

        if compose_now {
            // A direct frame skips composition on the software path; returning
            // to Vulkan repaints the whole target through the mode switch.
            let software = self.presented.is_some() || scene::software(self);
            let client = !software && self.gpu_scan_out_fake(&mut gpu.canvas);
            let software =
                software || (self.scanout.is_some() && !client && !self.has_gpu_target());

            if gpu.software != software {
                self.dirty.add(self.bounds());
                gpu.software = software;

                self.software_backdrops(software);
            }

            if software {
                gpu.propagation.clear();
                gpu.caches.clear();

                // Direct present skips composition; nothing reads surface pixels.
                if self.presented.is_none() {
                    gpu.materialize_all(self);
                    gpu.imports.restore_pixels(self, true);
                }

                crate::backend::headless::compose(self, measure);
            } else {
                let start = measure.then(stilra_sys::time::monotonic_ns);
                crate::render::hdr_surface::plan(self);
                gpu.propagation.apply(self, &mut gpu.caches);
                gpu.merge_dirty(self);

                if measure {
                    let pixels = self.dirty.iter().map(|rect| rect.w as u64 * rect.h as u64);
                    self.trace
                        .push(Event::Number("gpu-damage-px", pixels.sum()));
                }

                let (fd, refiltered) = match gpu.resize_headless(self).and_then(|()| gpu.draw(self))
                {
                    Ok(frame) => frame,
                    Err(cause) => return self.gpu_lost_compose(gpu, cause, poll, measure),
                };

                if refiltered != 0 {
                    self.trace
                        .push(Event::Number("gpu-blur", refiltered as u64));
                }

                self.gpu_scanned_out_fake(fd.as_fd(), client);
                self.audit_images(&mut gpu.canvas);
                poll.watch(fd.as_fd(), COMPLETE)?;

                if !self.fake_kms_clock {
                    callbacks::submit(self);
                    self.dma_release.submit();
                }

                gpu.profile_fence = stilra_trace::profile::span!(
                    "fence",
                    [gpu.profile_frame.unwrap_or(0), 0, 0, 0]
                );
                gpu.pending = Some(fd);
                self.dirty.clear();

                if let Some(start) = start {
                    self.trace.push(Event::Number(
                        "compose-ns",
                        stilra_sys::time::monotonic_ns() - start,
                    ));
                }

                gpu.measured_ns = start;
            }
        }

        if !self.fake_kms_clock && gpu.pending.is_none() && self.dma_release.pending() {
            self.dma_release.submit();
            self.finish_dma_release();
        }

        self.gpu = Some(gpu);

        Ok(())
    }

    /// The GPU frame: BGRA8 bytes, or XRGB2101010 PQ words on an HDR output
    /// (with mixed outputs, SDR outputs widened to ten bits).
    pub fn dump_gpu(&mut self) -> Result<Option<Vec<u8>>> {
        let hdr = self.output_color.is_some();
        let mixed = self.mixed_hdr();
        let Some(gpu) = self.gpu.as_mut().filter(|gpu| !gpu.software) else {
            return Ok(None);
        };

        if mixed {
            let sdr = gpu.canvas.dump()?;
            let Some(mut codes) = gpu.canvas.dump_codes()? else {
                return Ok(None);
            };

            hdr::widen_sdr_outputs(self, &mut codes, &sdr);

            Ok(Some(codes))
        } else if hdr {
            gpu.canvas.dump_codes()
        } else {
            gpu.canvas.dump().map(Some)
        }
    }
}

pub fn initial_frame(state: &mut State, poll: &Poll) -> Result<()> {
    if state.gpu.is_some() {
        state.copier.prepare(state.gpu.as_ref());
        state.headless_compose(poll, false)?;
    } else {
        state.prepare_present();
        state.compose();
    }

    Ok(())
}
