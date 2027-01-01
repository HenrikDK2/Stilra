use crate::backend::kms::scanout::composed::ScanoutComposedState;
use crate::backend::kms::scanout::composed::fake::ComposedFakeState;
use crate::render::direct::DirectState;
use crate::render::gpu::audit::GpuAuditState;
use crate::render::gpu::dumb::GpuDumbPeerState;
use crate::render::gpu::dumb::GpuDumbRenderer;
use crate::render::gpu::lost::GpuLostPeerState;
use crate::render::gpu::offscreen::GpuOffscreenRenderer;
use crate::render::gpu::options::GpuOptionsPeerState;
use crate::render::gpu::shm_holds::GpuShmHoldsNearRenderer;
use crate::{
    profile::motion::ProfileMotionState as _,
    render::{
        entry::EntryState as _, gpu::capture::CaptureStateOps as _,
        views::frame::ViewsFrameState as _,
    },
    trace::TraceState as _,
};
pub(crate) mod audit;
mod banner;
pub(crate) mod callbacks;
#[cfg(feature = "unit-tests")]
pub(crate) use callbacks::test_client;
pub(crate) mod capture;
pub(crate) use capture::CAPTURE;
mod color;
mod compose;
mod cursor;
pub(crate) mod damage;
mod display;
pub(crate) mod dumb;
pub(crate) mod dump;
pub(crate) use wm_gpu::dumb::DumbTarget;
pub(crate) mod dmabuf;
mod effects;
#[cfg(feature = "testing")]
pub(crate) mod emulated;
pub(crate) mod fallback;
mod ghost;
mod hdr;
mod hdr_direct;
pub(crate) mod hdr_scene;
pub(crate) mod kms;
pub(crate) mod lazy;
pub mod lost;
mod occlusion;
pub(crate) mod offscreen;
pub(crate) mod options;
mod overview;
pub(crate) mod pinned;
pub(crate) mod propagation;
pub(crate) mod retention;
mod scene;
pub(crate) mod shm_holds;
#[cfg(feature = "unit-tests")]
pub(crate) mod test_vulkan;
mod underlay;
pub(crate) mod view;
use crate::{state::State, trace::Event};
pub(crate) use shm_holds::TOKEN as SHM_HOLD;
pub(crate) const HIDDEN_SNAPSHOT: u64 = (1 << 57) + 22;
pub(crate) use wm_gpu::staging::STAGING_IDLE;
use wm_gpu::{coalesce, profile_jobs, profile_probe, shm_import};

pub use options::Selection;

#[cfg(feature = "testing")]
pub(crate) use options::LAVAPIPE_NOTICE;
#[cfg(feature = "testing")]
pub(crate) use options::lavapipe_noticed;
use std::{io::Result, os::fd::AsFd};
use stilra_sys::event::Poll;
use wm_gpu_model::sim;

pub use wm_gpu::COMPLETE;

/// The device of the open renderer, which the dma-buf copier shares.
#[inline]
pub(crate) fn device(
    gpu: &Option<Renderer>,
) -> Option<&std::rc::Rc<stilra_sys_vulkan::vk::Device>> {
    gpu.as_ref().map(|gpu| gpu.core.device())
}

/// The root's renderer: the Vulkan renderer proper (`wm_gpu::Renderer`) and
/// what painting `State`'s scene keeps between frames.
pub struct Renderer {
    /// Boxed: the renderer moves in and out of `State` several times a frame.
    pub core: Box<wm_gpu::Renderer<stilra_sys_vulkan::vk::Canvas>>,
    propagation: propagation::Propagation,
    retention: retention::Retention,
    caches: effects::BlurCaches,
    overview: overview::Overview,
    imports: dmabuf::Imports,
    /// Client buffers held for a GPU copy, and their imports.
    shm_holds: shm_holds::Holds,
    native: hdr::NativeImages,
    cursor: cursor::Sprite,
    banner: banner::Texture,
    color: color::Textures,
    /// Whether the last frame on the active view used the unified 10-bpc HDR scene.
    hdr_scene: bool,
}

impl Renderer {
    pub(crate) fn new(core: wm_gpu::Renderer<stilra_sys_vulkan::vk::Canvas>) -> Self {
        Self {
            core: Box::new(core),
            propagation: propagation::Propagation::default(),
            retention: retention::Retention::default(),
            caches: effects::BlurCaches::default(),
            overview: overview::Overview::default(),
            imports: dmabuf::Imports::default(),
            shm_holds: shm_holds::Holds::default(),
            native: hdr::NativeImages::default(),
            cursor: cursor::Sprite::default(),
            banner: banner::Texture::default(),
            color: color::Textures::default(),
            hdr_scene: false,
        }
    }

    /// Syncs unified HDR mode transitions, plans HDR paths, propagates backdrop
    /// damage, and coalesces output damage before drawing a frame.
    pub(super) fn prepare_frame(&mut self, state: &mut State) {
        if hdr_scene::sync_mode(&mut self.hdr_scene, state) {
            self.caches.clear();
            self.overview.forget();
        }

        crate::render::hdr_surface::plan(state, Some(self));
        self.propagation.apply(state, &mut self.caches);
        self.merge_dirty(state);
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
        self.overview.plan(state, &self.core.canvas);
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

            dmabuf::land_reads(self);
            self.finish_gpu_capture()?;
            self.present_emulated()?;

            if !self.clock.fake_kms {
                crate::commit::dmabuf::release::DmabufReleaseStateOps::finish_dma_release(self);
                let ready = callbacks::complete(self, Some(refresh));
                self.render.gpu.as_mut().unwrap().core.completed_callbacks = ready;
            }

            let gpu = self.render.gpu.as_mut().unwrap();
            gpu.core.publish_gpu_profile();

            self.clock.seq += 1;
            self.trace_frame(None, self.clock.seq, self.clock.fake_kms);
            if !self.clock.fake_kms {
                self.lock_frame_shown(self.clock.seq);
            }

            let follows = !self.dirty.is_empty();
            self.complete_gpu_staging(poll, follows);
        }

        Ok(())
    }

    pub fn headless_compose(&mut self, poll: &Poll) -> Result<()> {
        self.headless_compose_inner(poll, true)
    }

    pub(super) fn headless_compose_inner(&mut self, poll: &Poll, retry: bool) -> Result<()> {
        self.note_headless_cursor();

        let Some(pending) = self
            .render
            .gpu
            .as_ref()
            .map(|gpu| gpu.core.pending.is_some())
        else {
            return Err(std::io::Error::other("no renderer to compose with"));
        };

        let mut gpu = self.render.gpu.take().unwrap();
        let drawn =
            cursor::frames_cursor() && (self.render.output_color.is_some() || dumb::emulating());
        cursor::sync(&mut gpu.cursor, self, drawn);
        display::damage(self);
        self.render.gpu = Some(gpu);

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
            return self.gpu_lost_compose(gpu, lost::import_error(), poll, retry);
        }

        if compose_now {
            // A direct frame skips composition; returning to Vulkan repaints the whole
            // target through the mode switch.
            if self.direct.presented.is_some() {
                self.render.gpu = Some(gpu);
                self.present_direct();
                gpu = self
                    .render
                    .gpu
                    .take()
                    .expect("direct presentation keeps the renderer");
            }

            let direct = self.direct.presented.is_some();
            // Without a GPU target (the fake dumb buffer) Vulkan composes all the same.
            let client = if direct {
                false
            } else {
                let client = self.gpu_scan_out_fake(&mut gpu.core.canvas);
                self.render.gpu = Some(gpu);
                self.repair_scanout_leases(client);
                gpu = self
                    .render
                    .gpu
                    .take()
                    .expect("lease repair keeps the renderer");
                client
            };

            if gpu.core.direct && !direct {
                self.dirty.add(self.drawn_area());
            }
            gpu.core.direct = direct;

            if direct {
                gpu.core.capture.invalidate_completed();
                gpu.propagation.clear();
                gpu.caches.clear();
            } else {
                if !self.has_gpu_target() && self.owns_gpu_chain() {
                    self.retire_gpu_targets_for_dumb();
                }

                gpu.prepare_frame(self);

                let frame = gpu.fit(self).and_then(|()| {
                    if dumb::emulating() {
                        gpu.request_mirror(self);
                    }
                    gpu.draw(self)
                });
                let (fd, refiltered) = match frame {
                    Ok(frame) => frame,
                    Err(cause) => return self.gpu_lost_compose(gpu, cause, poll, retry),
                };
                sim::record(gpu.core.canvas.sim_counters_active());

                if refiltered != 0 {
                    self.trace
                        .push(Event::Number("gpu-blur", refiltered as u64));
                }

                gpu = watch_or_restore(&mut self.render.gpu, gpu, || {
                    poll.watch(fd.as_fd(), COMPLETE)
                })?;

                self.gpu_scanned_out_fake(fd.as_fd(), client);
                self.audit_images(&mut gpu.core.canvas);

                if !self.clock.fake_kms {
                    callbacks::submit(self);
                    self.sync.release.submit();
                }

                gpu.core.profile_fence = stilra_trace::profile::span!(
                    "fence",
                    [gpu.core.profile_frame.unwrap_or(0), 0, 0, 0]
                );
                gpu.core.pending = Some(fd);
                self.dirty.clear();
            }
        }

        if !self.clock.fake_kms && gpu.core.pending.is_none() && self.sync.release.pending() {
            self.sync.release.submit();
            crate::commit::dmabuf::release::DmabufReleaseStateOps::finish_dma_release(self);
        }

        self.render.gpu = Some(gpu);

        self.finish_emulated_frame(poll)
    }
}

pub(super) fn watch_or_restore<T>(
    slot: &mut Option<T>,
    gpu: T,
    watch: impl FnOnce() -> Result<()>,
) -> Result<T> {
    match watch() {
        Ok(()) => Ok(gpu),
        Err(err) => {
            *slot = Some(gpu);
            Err(err)
        }
    }
}

pub fn initial_frame(state: &mut State, poll: &Poll) -> Result<()> {
    state
        .render
        .copier
        .prepare(crate::gpu::device(&state.render.gpu));
    state.headless_compose(poll)
}
