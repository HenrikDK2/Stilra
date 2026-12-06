use super::{Renderer, coalesce, color, effects, hdr, lost, scene};
use crate::diagnostics::{Frames, VulkanStages};
use crate::{state::State, trace::Event};
use std::{io::Result, os::fd::OwnedFd};
use stilra_sys::time::monotonic_ns;
use stilra_sys::vk::Uploads;
use wm_core::layout::Rect;

impl Renderer {
    /// Records and submits a frame; returns its fence and how many backdrop rects it filtered.
    pub(super) fn draw(&mut self, state: &mut State) -> Result<(OwnedFd, usize)> {
        let _compose = stilra_trace::profile::span!("compose");
        self.publish_gpu_profile();
        let profiling = stilra_trace::profile::enabled();
        self.canvas.profile_gpu(profiling);
        self.profile_frame = profiling.then(|| state.seq.wrapping_add(1));
        let warning_start = Frames::start(state.presentation_clock);
        let trace_enabled = state.trace.enabled();
        let trace = self.trace_stages && trace_enabled;
        let start = warning_start.or_else(|| trace.then(monotonic_ns));
        let mut prepared = (0, 0);

        if start.is_some() {
            self.canvas.start_submission_timing();
        }

        let result = self.draw_scene(state, start.is_some().then_some(&mut prepared));

        if let Some(start) = start {
            let end = monotonic_ns();
            let submitted = self.canvas.take_submission_timing();
            let stages = result
                .as_ref()
                .ok()
                .zip(submitted)
                .map(|(_, (wait, submit, export))| {
                    let (uploaded, blurred) = prepared;

                    VulkanStages {
                        upload: uploaded - start - wait,
                        blur: blurred - uploaded,
                        draw: submit - blurred,
                        submit: export - submit,
                        fence_export: end - export,
                        wait,
                    }
                });

            if warning_start.is_some() {
                state.record_compose(start, end, stages);
            }

            if trace && let (Some(stages), Ok((_, refiltered))) = (stages, &result) {
                state.trace.push(Event::VulkanCompose(stages, *refiltered));
            }
        }

        if trace_enabled && result.is_ok() {
            let (cached, retired) = self.canvas.texture_counts();
            state.trace.push(Event::Text(
                format!("vk-textures cached={cached} retired={retired}").into(),
            ));
        }

        result
    }

    fn draw_scene(
        &mut self,
        state: &mut State,
        prepared: Option<&mut (u64, u64)>,
    ) -> Result<(OwnedFd, usize)> {
        let upload = stilra_trace::profile::span!("upload");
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

        drop(upload);
        uploads.gpu_boundary("gpu-prepare");
        let uploaded = prepared.as_ref().map(|_| monotonic_ns());
        let blur = stilra_trace::profile::span!("blur");
        let (backdrops, refiltered) = effects::prepare(state, &mut uploads, &mut self.caches)?;
        drop(blur);
        uploads.gpu_boundary("gpu-effects");

        if let (Some(prepared), Some(uploaded)) = (prepared, uploaded) {
            *prepared = (uploaded, monotonic_ns());
        }

        Ok((record_and_submit(state, uploads, &backdrops)?, refiltered))
    }

    pub(super) fn publish_gpu_profile(&mut self) {
        let Some(frame) = self.profile_frame else {
            return;
        };

        let mut ready = false;
        self.canvas.gpu_timings(|timing| {
            ready = true;
            let args = [
                frame,
                timing.duration_ns,
                timing.uncertainty_ns.unwrap_or(0),
                u64::from(timing.start_ns.is_some()),
            ];

            if let Some(start) = timing.start_ns {
                stilra_trace::profile::interval(timing.stage, start, timing.duration_ns, args);
            } else {
                stilra_trace::profile::instant!(timing.stage, args);
            }
        });

        if ready {
            self.profile_frame = None;
        }
    }
}

fn record_and_submit(
    state: &State,
    uploads: Uploads<'_>,
    backdrops: &effects::Backdrops,
) -> Result<OwnedFd> {
    if let Some(output) = &state.sdr_output {
        let damage = state
            .dirty
            .iter()
            .map(|r| r.clip(state.bounds()))
            .filter(|r| scene::visible(*r))
            .map(scene::area);
        return uploads.tuned_output(
            color::LUT,
            &hdr::shader(&output.transform, true),
            damage,
            |paint| {
                let _record = stilra_trace::profile::span!("record");
                scene::paint(state, paint, backdrops)?;
                lost::check(lost::Point::Submit)
            },
            scene::indicator(state, false),
        );
    }

    let mut paint = uploads.paint();
    let record = stilra_trace::profile::span!("record");
    scene::paint(state, &mut paint, backdrops)?;
    drop(record);
    lost::check(lost::Point::Submit)?;

    let _submit = stilra_trace::profile::span!("submit");

    hdr::submit(state, paint)
}
