//! KMS owns presentation timing. The render fence travels with the plane request.
use super::lost;
use crate::render::gpu::compose::GpuCompose;
use crate::render::gpu::dmabuf::ImportsSample as _;
use crate::render::gpu::frame_plan::GpuFramePlan;
use crate::render::gpu::lost::GpuLostPeerState;
use crate::render::gpu::offscreen::GpuOffscreenRenderer;
use crate::render::gpu::options::GpuOptionsState;
use crate::render::views::frame::ViewsFrameState as _;
use crate::scanout::KmsScanoutState;
use crate::scanout::composed::ScanoutComposedState;
use crate::scanout::refusal::ScanoutRefusalState as _;
use crate::state::State;
use std::os::fd::AsFd;
use wm_compose::gpu_targets::GpuTargetState;
use wm_kms::scanout::device::Device;
use wm_kms::scanout::request::CursorImage;

/// Gpu kms behaviour of the compositor.
trait GpuKmsOwnState {
    /// A client buffer scans out directly: Vulkan composes nothing this frame, and its
    /// caches no longer describe the target, which repaints whole on return.
    fn enter_direct_frame(&mut self, gpu: &mut wm_state::GpuRenderer);
    fn scan_out_with_lease_repair(
        &mut self,
        device: &mut (impl Device + ?Sized),
        cursor: Option<CursorImage>,
    ) -> bool;
}

impl GpuKmsOwnState for State {
    fn enter_direct_frame(&mut self, gpu: &mut wm_state::GpuRenderer) {
        if !gpu.core.direct {
            self.dirty.add(self.drawn_area());
            gpu.caches.clear();
            gpu.propagation.clear();
        }

        gpu.core.direct = true;
        gpu.core.capture.invalidate_completed();
    }

    fn scan_out_with_lease_repair(
        &mut self,
        device: &mut (impl Device + ?Sized),
        cursor: Option<CursorImage>,
    ) -> bool {
        let client = self.scan_out(device, cursor).is_some();
        self.repair_scanout_leases(client);
        client
    }
}

/// Gpu kms behaviour of the compositor.
pub(crate) trait GpuKmsState {
    /// Returns (client primary, GPU primary). Otherwise the dumb buffer is needed.
    fn kms_compose(
        &mut self,
        device: &mut (impl Device + ?Sized),
        cursor: Option<CursorImage>,
        software_cursor: bool,
        clips_damage: &mut Vec<wm_core::layout::Rect>,
    ) -> (bool, bool);
    fn recover_hold_error(
        &mut self,
        device: &mut (impl Device + ?Sized),
        cursor: Option<CursorImage>,
    ) -> (bool, bool);
}

impl GpuKmsState for State {
    fn kms_compose(
        &mut self,
        device: &mut (impl Device + ?Sized),
        cursor: Option<CursorImage>,
        software_cursor: bool,
        clips_damage: &mut Vec<wm_core::layout::Rect>,
    ) -> (bool, bool) {
        let Some(mut gpu) = self.render.gpu.take() else {
            return (self.scan_out_with_lease_repair(device, cursor), false);
        };

        gpu.imports.begin_compose(&mut self.trace);
        // Without a plane an HDR output draws the pointer in the GPU light pass (the
        // plane's raw ARGB sprite would bypass the SDR to PQ transform); an SDR output
        // blits the oversized sprite in its display pass.
        let in_pass = software_cursor
            && (self.render.output_color.is_none() || self.render.sdr_output.is_none());
        let eligible =
            (!software_cursor || in_pass) && self.direct.presented.is_none() && !gpu.imports.lost;

        // The monitor may have moved on the desktop, or come back as another one.
        if eligible && let Err(error) = gpu.fit(self) {
            self.gpu_lost(gpu, error, &self.sync.poll.clone());
            return (self.scan_out_with_lease_repair(device, cursor), false);
        }

        let client = if eligible {
            self.gpu_scan_out(device, &mut gpu.core.canvas, cursor)
        } else {
            self.scan_out(device, cursor).is_some()
        };

        self.render.gpu = Some(gpu);
        self.repair_scanout_leases(client);
        let mut gpu = self
            .render
            .gpu
            .take()
            .expect("lease repair keeps the renderer");

        if eligible && !client && self.has_gpu_target() {
            if gpu.core.direct {
                self.dirty.add(self.drawn_area());
            }

            let drawn = in_pass || self.scanout_cursor_refused();
            super::cursor::sync(&mut gpu.cursor, self, drawn);
            wm_gpu_paint::display::damage(self);
            gpu.prepare_frame(self);

            match gpu.draw(self) {
                Ok((fence, _)) => {
                    self.gpu_scanned_out(fence.as_fd(), false);

                    if self.has_gpu_target() {
                        // Watched only for a capture; the flip reads the signal time.
                        if let Err(error) = gpu.core.hold(fence, &self.sync.poll) {
                            self.gpu_lost(gpu, error, &self.sync.poll.clone());
                            return self.recover_hold_error(device, cursor);
                        }

                        gpu.core.direct = false;
                        clips_damage.clear();
                        clips_damage.extend(self.dirty.iter().map(|rect| self.on_monitor(rect)));
                        self.dirty.clear();
                        self.render.gpu = Some(gpu);
                        let submit_id = self.gpu_profile_submit_id().unwrap_or(0);

                        if let Some(gpu) = &mut self.render.gpu {
                            gpu.core.profile_fence = stilra_trace::profile::span!(
                                "fence",
                                [gpu.core.profile_frame.unwrap_or(0), submit_id, 0, 0]
                            );
                        }

                        return (false, true);
                    }
                }
                Err(error) => {
                    self.gpu_lost(gpu, error, &self.sync.poll.clone());
                    return (self.scan_out_with_lease_repair(device, cursor), false);
                }
            }

            self.render.gpu = Some(gpu);
            self.scan_out_with_lease_repair(device, cursor);
            gpu = self
                .render
                .gpu
                .take()
                .expect("lease repair keeps the renderer");
        }

        self.cancel_gpu_frame();

        // No GPU target: Vulkan composes into the dumb buffer through its mirror.
        let dumb = !client && self.direct.presented.is_none();

        if dumb && !gpu.imports.lost {
            self.render.gpu = Some(gpu);
            return (false, false);
        }

        if gpu.imports.lost {
            self.gpu_lost(gpu, lost::import_error(), &self.sync.poll.clone());
        } else {
            self.enter_direct_frame(&mut gpu);
            self.render.gpu = Some(gpu);
        }

        (client, false)
    }

    fn recover_hold_error(
        &mut self,
        device: &mut (impl Device + ?Sized),
        cursor: Option<CursorImage>,
    ) -> (bool, bool) {
        self.drop_gpu_targets();
        (self.scan_out_with_lease_repair(device, cursor), false)
    }
}
