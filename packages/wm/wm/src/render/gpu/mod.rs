mod audit;
mod banner;
mod callbacks;
#[cfg(test)]
pub(crate) use callbacks::test_client;
mod capture;
pub(crate) use capture::CAPTURE;
mod color;
mod compose;
mod cursor;
mod damage;
mod display;
mod dumb;
mod dump;
pub(crate) use wm_gpu::dumb::DumbTarget;
pub(crate) mod dmabuf;
mod effects;
mod fallback;
mod ghost;
mod hdr;
mod kms;
mod lazy;
pub mod lost;
mod occlusion;
mod offscreen;
mod options;
mod overview;
pub(crate) mod pinned;
mod propagation;
mod retention;
mod scene;
pub(crate) mod shm_holds;
mod underlay;
use crate::{state::State, trace::Event};
pub(crate) use shm_holds::TOKEN as SHM_HOLD;
pub(crate) use wm_gpu::staging::STAGING_IDLE;
use wm_gpu::{coalesce, profile_jobs, profile_probe, shm_import};

pub use options::Selection;

#[cfg(feature = "testing")]
pub(crate) use options::{LAVAPIPE_NOTICE, lavapipe_noticed};
use std::io::Result;
use std::os::fd::AsFd;
use stilra_sys::event::Poll;

pub use wm_gpu::COMPLETE;

/// The root's renderer: the Vulkan renderer proper (`wm_gpu::Renderer`) and
/// what painting `State`'s scene keeps between frames.
pub struct Renderer {
    pub core: wm_gpu::Renderer,
    propagation: propagation::Propagation,
    retention: retention::Retention,
    caches: effects::BlurCaches,
    overview: overview::Chrome,
    imports: dmabuf::Imports,
    /// Client buffers held for a GPU copy, and their imports.
    shm_holds: shm_holds::Holds,
    native: hdr::NativeImages,
    cursor: cursor::Sprite,
    banner: banner::Texture,
    color: color::Textures,
}

impl Renderer {
    pub(crate) fn new(core: wm_gpu::Renderer) -> Self {
        Self {
            core,
            propagation: propagation::Propagation::default(),
            retention: retention::Retention::default(),
            caches: effects::BlurCaches::default(),
            overview: overview::Chrome::default(),
            imports: dmabuf::Imports::default(),
            shm_holds: shm_holds::Holds::default(),
            native: hdr::NativeImages::default(),
            cursor: cursor::Sprite::default(),
            banner: banner::Texture::default(),
            color: color::Textures::default(),
        }
    }

    pub fn forget(&mut self, id: u32) {
        self.propagation.forget(id);
        self.core.damage.remove(&id);
        self.drop_shm_hold(id);
        self.core.canvas.discard_texture(id);
        self.imports.forget(id);
    }

    /// Replaces the output damage with fewer, larger rects: the frame then
    /// records a few draws per surface instead of a few per damaged line.
    /// Grown damage repaints unchanged pixels identically, and effects
    /// refilter stale cells under it before painting.
    fn merge_dirty(&mut self, state: &mut State) {
        let _damage = stilra_trace::profile::span!("damage");
        capture::record(&mut self.core.capture, state);
        scene::erase_indicator(state);
        state.gpu_repair_damage();
        coalesce::paint(&state.dirty, &mut self.core.merged);
        state.dirty.clear();

        for &rect in &self.core.merged {
            state.dirty.add(rect);
        }
    }
}

impl State {
    pub fn gpu_busy(&self) -> bool {
        self.render
            .gpu
            .as_ref()
            .is_some_and(|gpu| gpu.core.pending.is_some())
    }

    pub fn gpu_complete(&mut self, poll: &Poll, refresh: u32) -> Result<()> {
        if let Some(fd) = self
            .render
            .gpu
            .as_mut()
            .and_then(|gpu| gpu.core.pending.take())
        {
            poll.unwatch(fd.as_fd())?;
            let gpu = self.render.gpu.as_mut().unwrap();
            drop(gpu.core.profile_fence.take());
            gpu.core.job_fence_wake(fd.as_fd());

            // A signalled fence does not say the frame finished: ask the device.
            if let Err(cause) = gpu
                .core
                .canvas
                .reap_completed()
                .and_then(|_| lost::check(lost::Point::Fence))
            {
                let mut gpu = self.render.gpu.take().unwrap();
                gpu.core.pending = Some(fd);
                self.gpu_lost(gpu, cause, poll);

                return Ok(());
            }

            if self.trace.enabled() {
                // After the reap, so a frame's own removals never read as retained.
                let (cached, retired) = gpu.core.canvas.texture_counts();
                let text = format!("vk-textures cached={cached} retired={retired}");
                self.trace.push(crate::trace::Event::Text(text.into()));
            }

            self.finish_gpu_capture()?;
            self.present_emulated()?;

            if !self.fake_kms_clock {
                self.finish_dma_release();
                let ready = callbacks::complete(self, Some(refresh));
                self.render.gpu.as_mut().unwrap().core.completed_callbacks = ready;
            }

            let gpu = self.render.gpu.as_mut().unwrap();
            gpu.core.publish_gpu_profile();

            if let Some(start) = gpu.core.measured_ns.take() {
                // Recording, submission and GPU execution until the fence wakes the loop.
                let elapsed = stilra_sys::time::monotonic_ns() - start;
                self.trace.push(Event::Number("gpu-compose-ns", elapsed));
            }

            self.seq += 1;
            self.trace_frame(None, self.seq, self.fake_kms_clock);
            if !self.fake_kms_clock {
                self.lock_frame_shown(self.seq);
            }

            let follows = !self.dirty.is_empty();
            let gpu = self.render.gpu.as_mut().unwrap();

            if let Err(cause) = gpu.core.staging.completed(poll, follows, &gpu.core.canvas) {
                let gpu = self.render.gpu.take().unwrap();
                self.gpu_lost(gpu, cause, poll);
            }
        }

        Ok(())
    }

    pub fn headless_compose(&mut self, poll: &Poll, measure: bool) -> Result<()> {
        self.note_headless_cursor();

        let Some(pending) = self
            .render
            .gpu
            .as_ref()
            .map(|gpu| gpu.core.pending.is_some())
        else {
            return Err(std::io::Error::other("no renderer to compose with"));
        };

        if let Some(mut gpu) = self.render.gpu.take() {
            let drawn = crate::backend::headless::frames_cursor()
                && (self.render.output_color.is_some() || dumb::emulating());
            gpu.cursor.sync(self, drawn);
            display::damage(self);
            self.render.gpu = Some(gpu);
        }

        let compose_now = !pending && !self.dirty.is_empty();

        if compose_now {
            // Held client buffers have no texture contents until restored. Prepare
            // while the GPU is still attached: with it taken, the software-only
            // first-buffer shortcut would move held buffers out of reach of
            // texture uploads.
            self.prepare_present();
        }

        let mut gpu = self.render.gpu.take().unwrap();
        gpu.imports.begin_compose(&mut self.trace);

        if gpu.imports.lost {
            return self.gpu_lost_compose(gpu, lost::import_error(), poll, measure);
        }

        if compose_now {
            // A direct frame skips composition; returning to Vulkan repaints the whole
            // target through the mode switch.
            let direct = self.presented.is_some();
            // Without a GPU target (the fake dumb buffer) Vulkan composes all the same.
            let client = !direct && self.gpu_scan_out_fake(&mut gpu.core.canvas);

            if gpu.core.direct != direct {
                self.dirty.add(self.bounds());
                gpu.core.direct = direct;
            }

            if direct {
                gpu.propagation.clear();
                gpu.caches.clear();
                crate::backend::headless::present_direct(self, measure);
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

                if dumb::emulating() {
                    gpu.request_mirror(self);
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
                self.audit_images(&mut gpu.core.canvas);
                poll.watch(fd.as_fd(), COMPLETE)?;

                if !self.fake_kms_clock {
                    callbacks::submit(self);
                    self.dma_release.submit();
                }

                gpu.core.profile_fence = stilra_trace::profile::span!(
                    "fence",
                    [gpu.core.profile_frame.unwrap_or(0), 0, 0, 0]
                );
                gpu.core.pending = Some(fd);
                self.dirty.clear();

                if let Some(start) = start {
                    self.trace.push(Event::Number(
                        "compose-ns",
                        stilra_sys::time::monotonic_ns() - start,
                    ));
                }

                gpu.core.measured_ns = start;
            }
        }

        if !self.fake_kms_clock && gpu.core.pending.is_none() && self.dma_release.pending() {
            self.dma_release.submit();
            self.finish_dma_release();
        }

        self.render.gpu = Some(gpu);

        Ok(())
    }
}

pub fn initial_frame(state: &mut State, poll: &Poll) -> Result<()> {
    state.render.copier.prepare(state.render.gpu.as_ref());
    state.headless_compose(poll, false)
}
