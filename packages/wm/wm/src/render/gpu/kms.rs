//! KMS owns presentation timing. The render fence travels with the plane request.
use super::{lost, scene};
use crate::backend::kms::scanout::{CursorImage, Device};
use crate::state::State;
use std::os::fd::AsFd;

impl State {
    /// CPU blur tiles exist only for software frames: drop them and stop warming
    /// more once Vulkan composes again, resume warming when software returns.
    pub(super) fn software_backdrops(&mut self, software: bool) {
        if !software {
            self.backdrop.reset();
        }

        self.backdrop
            .set_prewarm(software && self.gpu_recovery.is_none());
    }

    /// A frame composed on the CPU while a GPU renderer exists: the modeset frame
    /// (`Session::scan_out` plans no planes for it) has to prepare like any other.
    /// With Vulkan composing the dumb buffer (`State::gpu_compose_dumb`) it needs nothing.
    pub(crate) fn kms_software_frame(&mut self) {
        if !scene::software() {
            return;
        }

        if let Some(mut gpu) = self.gpu.take() {
            self.enter_software_frame(&mut gpu, false);
            self.gpu = Some(gpu);
        }
    }

    fn enter_software_frame(&mut self, gpu: &mut crate::gpu::Renderer, client: bool) {
        if !gpu.software {
            self.dirty.add(self.bounds());
            gpu.caches.clear();
            gpu.propagation.clear();
        }

        gpu.software = true;
        self.software_backdrops(true);

        if !client {
            // Software frames paint from surface pixels: textured-only surfaces
            // (banner, mixed HDR, veiled capture, modeset) need theirs back first.
            gpu.materialize_all(self);
            gpu.imports.restore_pixels(self, true);
        }
    }

    /// Returns (client primary, GPU primary). Otherwise the dumb buffer is needed.
    pub(crate) fn kms_compose(
        &mut self,
        device: &mut dyn Device,
        cursor: Option<CursorImage>,
        software_cursor: bool,
    ) -> (bool, bool) {
        let Some(mut gpu) = self.gpu.take() else {
            return (self.scan_out(device, cursor).is_some(), false);
        };

        gpu.imports.begin_compose(&mut self.trace);
        // Without a plane an HDR output draws the pointer in the GPU light pass (the
        // plane's raw ARGB sprite would bypass the SDR to PQ transform); an SDR output
        // blits the oversized sprite in its display pass.
        let in_pass = software_cursor && (self.output_color.is_none() || self.sdr_output.is_none());
        let eligible = (!software_cursor || in_pass)
            && !scene::software()
            && self.presented.is_none()
            && !gpu.imports.lost;
        let client = if eligible {
            self.gpu_scan_out(device, &mut gpu.canvas, cursor)
        } else {
            self.scan_out(device, cursor).is_some()
        };

        if eligible && !client && self.has_gpu_target() {
            if gpu.software {
                self.dirty.add(self.bounds());
            }

            gpu.cursor.sync(self, in_pass);
            crate::render::hdr_surface::plan(self);
            gpu.propagation.apply(self, &mut gpu.caches);
            gpu.merge_dirty(self);

            match gpu.draw(self) {
                Ok((fence, _)) => {
                    self.gpu_scanned_out(fence.as_fd(), false);

                    if self.has_gpu_target() {
                        // Watched only for a capture; the flip reads the signal time.
                        if let Err(error) = gpu.capture.hold(fence, &self.dma_poll) {
                            self.gpu_lost(gpu, error, &self.dma_poll.clone());
                            return (false, true);
                        }

                        if gpu.software {
                            self.software_backdrops(false);
                        }

                        gpu.software = false;
                        self.dirty.clear();
                        self.gpu = Some(gpu);
                        let submit_id = self.gpu_profile_submit_id().unwrap_or(0);

                        if let Some(gpu) = &mut self.gpu {
                            gpu.profile_fence = stilra_trace::profile::span!(
                                "fence",
                                [gpu.profile_frame.unwrap_or(0), submit_id, 0, 0]
                            );
                        }

                        return (false, true);
                    }
                }
                Err(error) => {
                    self.gpu_lost(gpu, error, &self.dma_poll.clone());
                    return (self.scan_out(device, cursor).is_some(), false);
                }
            }

            self.scan_out(device, cursor);
        }

        self.cancel_gpu_frame();

        // No GPU target: Vulkan composes into the dumb buffer through its mirror.
        let dumb = !client && !scene::software() && self.presented.is_none();

        if dumb && !gpu.imports.lost {
            self.gpu = Some(gpu);
            return (false, false);
        }

        if gpu.imports.lost {
            self.gpu_lost(gpu, lost::import_error(), &self.dma_poll.clone());
        } else {
            self.enter_software_frame(&mut gpu, client);
            self.gpu = Some(gpu);
        }

        (client, false)
    }
}
