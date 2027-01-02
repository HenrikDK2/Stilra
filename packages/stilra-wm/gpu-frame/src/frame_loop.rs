//! Composing and completing a frame of the headless and fake-KMS paths.

use crate::compose::GpuCompose;
use crate::direct::DirectState;
use crate::dmabuf;
use crate::dmabuf::sample::ImportsSample as _;
use crate::dumb;
use crate::dumb::GpuDumbPeerState;
use crate::dumb::GpuDumbRenderer;
use crate::dumb::emulating;
use crate::frame_plan::GpuFramePlan;
use crate::lost;
use crate::lost::GpuLostOwnState as _;
use crate::lost::GpuLostPeerState;
use crate::lost::recover_or_fail;
use crate::offscreen::GpuOffscreenRenderer;
use crate::scanout::KmsScanoutState;
use crate::scanout::composed::fake::ComposedFakeState;
use crate::scanout::refusal::ScanoutRefusalState as _;
use crate::staging::GpuStagingFrameState;
use crate::staging::GpuStagingState as _;
use crate::start::watch_or_restore;
use std::io::Error;
use std::io::Result;
use std::os::fd::AsFd;
use stilra_sys::event::Poll;
use wm_capture_ops::window::intake::WindowIntake as _;
use wm_compose::gpu_audit::GpuAuditState;
use wm_compose::gpu_targets::GpuTargetState;
use wm_gpu::COMPLETE;
use wm_gpu_model::sim;
use wm_gpu_paint::callbacks;
use wm_gpu_paint::display;
use wm_gpu_scene::cursor;
use wm_links::contracts::SessionLockPresentedState as _;
use wm_ops_base::profile::motion::ProfileMotionState as _;
use wm_ops_base::trace::TraceState as _;
use wm_render::entry::EntryState as _;
use wm_render::gpu_capture::CaptureStateOps as _;
use wm_render::views::frame::ViewsFrameState as _;
use wm_state::GpuRenderer as Renderer;
use wm_state::State;
use wm_trace_model::Event;

/// Behaviour of [`State`] for this module.
pub trait GpuModState: Sized {
    fn gpu_complete(&mut self, poll: &Poll, refresh: u32) -> Result<()>;

    fn headless_compose(&mut self, poll: &Poll) -> Result<()>;

    fn headless_compose_inner(&mut self, poll: &Poll, retry: bool) -> Result<()>;

    /// An emulated dumb buffer has the same synchronous presentation boundary as KMS.
    fn finish_emulated_frame(&mut self, poll: &stilra_sys::event::Poll) -> Result<()>;

    /// `gpu_lost`, then the frame that was owed, drawn at once on the fallback.
    fn gpu_lost_compose(
        &mut self,
        gpu: Renderer,
        cause: Error,
        poll: &Poll,
        retry: bool,
    ) -> Result<()>;
}

impl GpuModState for State {
    fn finish_emulated_frame(&mut self, poll: &stilra_sys::event::Poll) -> Result<()> {
        if emulating()
            && let Some(gpu) = &self.render.gpu
            && gpu.core.pending.is_some()
        {
            gpu.core.canvas.completed()?;
            let refresh = (self.drawn_output().refresh_mhz / 1000).max(1) as u32;
            self.gpu_complete(poll, refresh)?;
        }
        Ok(())
    }

    fn gpu_lost_compose(
        &mut self,
        gpu: Renderer,
        cause: Error,
        poll: &Poll,
        retry: bool,
    ) -> Result<()> {
        self.dirty.add(self.bounds());
        recover_or_fail(
            self,
            retry,
            cause,
            |state, cause| state.gpu_lost(gpu, cause, poll),
            |state| state.headless_compose_inner(poll, false),
        )
    }

    fn gpu_complete(&mut self, poll: &Poll, refresh: u32) -> Result<()> {
        if let Some(fd) = self
            .render
            .gpu
            .as_mut()
            .and_then(|gpu| gpu.core.pending.take())
        {
            poll.unwatch(fd.as_fd())?;
            let gpu = self
                .render
                .gpu
                .as_mut()
                .expect("the fence's renderer is attached");
            drop(gpu.core.profile_fence.take());
            gpu.core.job_fence_wake(fd.as_fd());

            // A signalled fence does not say the frame finished: ask the device.
            if let Err(cause) = gpu
                .core
                .canvas
                .reap_completed()
                .and_then(|_| lost::check(lost::Point::Fence))
            {
                let mut gpu = self
                    .render
                    .gpu
                    .take()
                    .expect("the fence's renderer is attached");
                gpu.core.pending = Some(fd);
                self.gpu_lost(gpu, cause, poll);

                return Ok(());
            }

            if self.trace.enabled() {
                // After the reap, so a frame's own removals never read as retained.
                let (cached, retired) = gpu.core.canvas.texture_counts();
                let text = format!("vk-textures cached={cached} retired={retired}");
                self.trace.push(wm_trace_model::Event::Text(text.into()));
            }

            dmabuf::land_reads(self, State::capture_commit);
            self.finish_gpu_capture()?;
            self.present_emulated()?;

            if !self.clock.fake_kms {
                wm_commit_dmabuf::release::DmabufReleaseStateOps::finish_dma_release(self);
                let output_id = self.arranger.output_id;
                let ready = callbacks::complete(self, Some(refresh), output_id);
                let gpu = self
                    .render
                    .gpu
                    .as_mut()
                    .expect("the renderer stays attached");
                gpu.core.completed_callbacks = ready;
            }

            let gpu = self
                .render
                .gpu
                .as_mut()
                .expect("the renderer stays attached");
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

    fn headless_compose(&mut self, poll: &Poll) -> Result<()> {
        self.headless_compose_inner(poll, true)
    }

    fn headless_compose_inner(&mut self, poll: &Poll, retry: bool) -> Result<()> {
        self.note_headless_cursor();

        let Some(mut gpu) = self.render.gpu.take() else {
            return Err(std::io::Error::other("no renderer to compose with"));
        };

        let pending = gpu.core.pending.is_some();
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

        let mut gpu = self.render.gpu.take().expect("the renderer stays attached");
        gpu.imports.begin_compose(&mut self.trace);

        if gpu.imports.lost {
            return self.gpu_lost_compose(gpu, lost::import_error(), poll, retry);
        }

        if compose_now {
            // A direct frame skips composition; returning to Vulkan repaints the whole
            // target through the mode switch.
            if self.direct.presented.is_some() {
                self.render.gpu = Some(gpu);
                self.scan_out_fake();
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
            wm_commit_dmabuf::release::DmabufReleaseStateOps::finish_dma_release(self);
        }

        self.render.gpu = Some(gpu);

        self.finish_emulated_frame(poll)
    }
}

/// Gpu lost behaviour of the compositor.
pub trait GpuLostState {
    /// Handles a poll wakeup of the renderer: a frame fence or the retry timer.
    fn gpu_wake(&mut self, token: u64, poll: &Poll, refresh: u32) -> Result<()>;
}

impl GpuLostState for State {
    fn gpu_wake(&mut self, token: u64, poll: &Poll, refresh: u32) -> Result<()> {
        match token {
            lost::RETRY => self.gpu_retry(poll),
            wm_gpu::staging::STAGING_IDLE => {
                self.gpu_staging_idle(poll);
                Ok(())
            }
            wm_render::gpu_capture::CAPTURE => {
                self.gpu_capture_wake(poll, State::gpu_lost);
                Ok(())
            }
            _ => self.gpu_complete(poll, refresh),
        }
    }
}
