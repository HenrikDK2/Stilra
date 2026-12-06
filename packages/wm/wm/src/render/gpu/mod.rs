mod callbacks;
mod capture;
pub(crate) use capture::CAPTURE;
mod coalesce;
mod color;
mod damage;
pub(crate) mod dmabuf;
mod effects;
mod hdr;
mod kms;
pub mod lost;
mod nested;
mod offscreen;
mod options;
mod propagation;
mod scene;
use crate::{render::Damage, state::State, trace::Event};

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
    software: bool,
    completed_callbacks: bool,
    propagation: propagation::Propagation,
    caches: effects::BlurCaches,
    /// Scratch list of merged damage rects, reused across frames.
    merged: Vec<Rect>,
    imports: dmabuf::Imports,
    native: hdr::NativeImages,
    color: color::Textures,
    /// Start of the measured frame in flight, for its GPU-inclusive compose time.
    measured_ns: Option<u64>,
}

impl Renderer {
    fn new(canvas: Canvas) -> Self {
        Self {
            canvas,
            damage: HashMap::new(),
            pending: None,
            capture: capture::Readback::default(),
            software: true,
            completed_callbacks: false,
            propagation: propagation::Propagation::default(),
            caches: effects::BlurCaches::default(),
            merged: Vec::new(),
            imports: dmabuf::Imports::default(),
            native: hdr::NativeImages::default(),
            color: color::Textures::default(),
            measured_ns: None,
        }
    }

    pub fn forget(&mut self, id: u32) {
        self.damage.remove(&id);
        self.imports.forget(id);
    }

    /// Replaces the output damage with fewer, larger rects: the frame then
    /// records a few draws per surface instead of a few per damaged line.
    /// Grown damage repaints unchanged pixels identically, and effects
    /// refilter stale cells under it before painting.
    fn merge_dirty(&mut self, state: &mut State) {
        scene::erase_indicator(state);
        state.gpu_repair_damage();
        coalesce::coalesce(state.dirty.iter(), coalesce::PAINT, &mut self.merged);
        state.dirty.clear();

        for &rect in &self.merged {
            state.dirty.add(rect);
        }
    }

    /// Records and submits a frame; returns its fence and how many backdrop rects it filtered.
    fn draw(&mut self, state: &mut State) -> Result<(OwnedFd, usize)> {
        let start = crate::diagnostics::Frames::start(state.presentation_clock);
        let result = self.draw_scene(state);
        state.log_compose(start);

        result
    }

    fn draw_scene(&mut self, state: &mut State) -> Result<(OwnedFd, usize)> {
        let mut uploads = self.canvas.uploads()?;
        let capture = state.capture.reads_frame();
        uploads.capture_output(capture)?;
        self.capture.record(state, capture);
        let mapped = |id| {
            state
                .surfaces
                .iter()
                .any(|surf| surf.id == id && surf.mapped)
        };

        let uses_lut = state.sdr_output.is_some() || color::cube(state).is_some();
        uploads.retain(|id| {
            (id == color::LUT && uses_lut)
                || state.surfaces.iter().any(|surface| {
                    surface.id == id && surface.mapped && surface.solid_pixel.is_none()
                })
                || scene::ghost_shown(state, id)
                || hdr::native_shown(state, id)
        });

        self.color.upload(state, &mut uploads)?;
        self.damage.retain(|id, _| mapped(*id));
        self.native.retain(mapped);
        scene::upload_ghosts(state, &mut uploads)?;
        self.imports.purge(&state.surfaces);

        for surf in &state.surfaces {
            // Hidden workspaces defer uploads; windows sliding out of one still draw.
            let shown = surf.rect.is_some() || surf.visual.is_some();

            if !shown || state.overlay_shows(surf.id) || surf.image_w <= 0 || surf.image_h <= 0 {
                continue;
            }

            if surf.solid_pixel.is_some() {
                continue;
            }

            let alpha = surf.alpha && !(state.effects_enabled && surf.force_opaque);
            let damage = self.damage.get(&surf.id).map(|(_, damage)| damage);
            let repaint = self
                .native
                .upload(&mut uploads, surf, damage, &mut self.merged)?;

            // Client dma-bufs are sampled in place; nothing to upload.
            if self.imports.bind(&mut uploads, surf, alpha)? {
                self.damage.remove(&surf.id);
                continue;
            }

            let native = surf.native_scaled_image();
            let (width, height) = native.map_or((surf.image_w, surf.image_h), |image| {
                (image.width, image.height)
            });
            let bounds = Rect::new(0, 0, width, height);

            let fresh = if native.is_some() {
                uploads.linear_texture(surf.id, width as u32, height as u32, alpha)?
            } else {
                uploads.texture(surf.id, width as u32, height as u32, alpha)?
            };
            let pixels = native.map_or(&surf.pixels, |image| &image.pixels);

            if fresh || repaint {
                uploads.write(surf.id, scene::area(bounds), pixels, &surf.solid_rows)?;
            } else if let Some((_, damage)) = self.damage.get(&surf.id) {
                let clipped = damage.iter().map(|r| r.clip(bounds));
                coalesce::coalesce(clipped, coalesce::UPLOAD, &mut self.merged);

                for &r in &self.merged {
                    if scene::visible(r) {
                        uploads.write(surf.id, scene::area(r), pixels, &surf.solid_rows)?;
                    }
                }
            }

            if let Some((_, damage)) = self.damage.get_mut(&surf.id) {
                damage.clear();
            }
        }

        let (backdrops, refiltered) = effects::prepare(state, &mut uploads, &mut self.caches)?;

        if let Some(output) = &state.sdr_output {
            let damage = state
                .dirty
                .iter()
                .map(|r| r.clip(state.bounds()))
                .filter(|r| scene::visible(*r))
                .map(scene::area);
            let fd = uploads.tuned_output(
                color::LUT,
                &hdr::shader(&output.transform, true),
                damage,
                |paint| {
                    scene::paint(state, paint, &backdrops)?;
                    lost::check(lost::Point::Submit)
                },
                scene::indicator(state, false),
            )?;
            return Ok((fd, refiltered));
        }

        let mut paint = uploads.paint();
        scene::paint(state, &mut paint, &backdrops)?;
        lost::check(lost::Point::Submit)?;

        Ok((hdr::submit(state, paint)?, refiltered))
    }
}

impl State {
    pub fn gpu_busy(&self) -> bool {
        self.gpu.as_ref().is_some_and(|gpu| gpu.pending.is_some())
    }

    pub fn gpu_complete(&mut self, poll: &Poll, refresh: u32) -> Result<()> {
        if let Some(fd) = self.gpu.as_mut().and_then(|gpu| gpu.pending.take()) {
            poll.unwatch(fd.as_fd())?;
            let gpu = self.gpu.as_ref().unwrap();

            // A signalled fence does not say the frame finished: ask the device.
            if let Err(cause) = gpu
                .canvas
                .completed()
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

            if let Some(start) = gpu.measured_ns.take() {
                // Recording, submission and GPU execution until the fence wakes the loop.
                let elapsed = stilra_sys::time::monotonic_ns() - start;
                self.trace.push(Event::Number("gpu-compose-ns", elapsed));
            }

            self.seq += 1;
            self.trace.push(Event::Number("frame", self.seq));
        }

        Ok(())
    }

    pub fn headless_compose(&mut self, poll: &Poll, measure: bool) -> Result<()> {
        let Some(pending) = self.gpu.as_ref().map(|gpu| gpu.pending.is_some()) else {
            crate::backend::headless::compose(self, measure);
            return Ok(());
        };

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
            }

            if software {
                gpu.propagation.clear();
                gpu.caches.clear();

                // Direct present skips composition; nothing reads surface pixels.
                if self.presented.is_none() {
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
                poll.watch(fd.as_fd(), COMPLETE)?;

                if !self.fake_kms_clock {
                    callbacks::submit(self);
                    self.dma_release.submit();
                }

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

    /// The GPU frame: BGRA8 bytes, or XRGB2101010 PQ words on an HDR output.
    pub fn dump_gpu(&mut self) -> Result<Option<Vec<u8>>> {
        let hdr = self.output_color.is_some();
        let Some(gpu) = self.gpu.as_mut().filter(|gpu| !gpu.software) else {
            return Ok(None);
        };

        if hdr {
            gpu.canvas.dump_codes()
        } else {
            gpu.canvas.dump().map(Some)
        }
    }
}

pub fn initial_frame(state: &mut State, poll: &Poll) -> Result<()> {
    if state.gpu.is_some() {
        state.copier.prepare();
        state.headless_compose(poll, false)?;
    } else {
        state.prepare_present();
        state.compose();
    }

    Ok(())
}
