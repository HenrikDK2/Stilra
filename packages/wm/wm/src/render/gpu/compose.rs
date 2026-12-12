use super::lazy::upload_commits;
use super::profile_jobs::{self, Job};
use super::profile_probe::Probe;
use super::{
    Renderer, coalesce, color, cursor, effects, ghost, hdr, lost, overview, pinned, scene,
};

use crate::diagnostics::{Frames, VulkanStages};
use crate::profile::surfaces;
use crate::{state::State, trace::Event};
use std::{io::Result, os::fd::OwnedFd};
use stilra_sys::time::monotonic_ns;
use stilra_sys_vulkan::vk::Uploads;
use wm_core::layout::Rect;

impl Renderer {
    /// Records and submits a frame; returns its fence and how many backdrop rects it filtered.
    pub(super) fn draw(&mut self, state: &mut State) -> Result<(OwnedFd, usize)> {
        let _compose = stilra_trace::profile::span!("compose");

        if !state.capture.reads_frame() && !state.frame.is_empty() {
            state.frame = Default::default();
        }

        self.core.publish_gpu_profile();
        let profiling = stilra_trace::profile::enabled();

        if profiling {
            state.note_compose_damage();
        }

        let job = (profiling && self.core.profile_deep.is_some()).then(|| {
            Job::new(
                state.seq,
                state.render.sdr_output.is_some(),
                state.render.output_color.is_some(),
            )
        });
        self.core.canvas.profile_gpu(profiling);
        self.core.canvas.profile_gpu_jobs(job.is_some());
        self.core.profile_job = None;
        self.core.profile_frame = profiling.then(|| state.seq.wrapping_add(1));
        let warning_start = Frames::start(state.presentation_clock);
        let trace_enabled = state.trace.enabled();
        let trace = self.core.trace_stages && trace_enabled;
        let start = warning_start.or_else(|| trace.then(monotonic_ns));
        let mut prepared = (0, 0);

        if start.is_some() {
            self.core.canvas.start_submission_timing();
        }

        let result = if let Some(job) = job {
            let probe = Probe::take(self.core.profile_probe.as_deref());
            let result =
                stilra_sys_vulkan::vk::profile_pipelines(job.id, profile_jobs::pipeline, || {
                    if probe == Probe::Pipeline {
                        self.core.canvas.measure_pipeline_setup()?;
                    }

                    let pressure = (probe == Probe::Allocation)
                        .then(|| self.core.canvas.offscreen_target(2048, 2048))
                        .transpose()?;

                    if let Some(target) = &pressure {
                        self.core.profile_allocation(job, target.allocation_bytes());
                    }

                    self.draw_scene(state, start.map(|_| &mut prepared), probe, job.id)
                });

            if result.is_ok() {
                self.core.submitted_job(job);
            }

            result
        } else {
            self.draw_scene(state, start.map(|_| &mut prepared), Probe::None, 0)
        };

        if let Some(start) = start {
            let end = monotonic_ns();
            let submitted = self.core.canvas.take_submission_timing();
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

        if result.is_ok() {
            state.release_uploaded_pixels(self);
            state.retire_shm_copies(self);
        }

        if result.is_ok() && self.core.canvas.has_transient_uploads() {
            self.core.staging.submitted();
        }

        result
    }

    #[expect(
        clippy::too_many_lines,
        reason = "quality backlog: extract named steps"
    )]
    fn draw_scene(
        &mut self,
        state: &mut State,
        prepared: Option<&mut (u64, u64)>,
        probe: Probe,
        job: u64,
    ) -> Result<(OwnedFd, usize)> {
        state.prepare_overview();

        // A frame drawn without the mirror leaves it stale: the next one reads it whole.
        if !self.core.mirror.requested {
            self.core.canvas.drop_mirror();
        }

        let overview_visible = state.render.anim.overview.visible();
        let evicted: Vec<u32> = state
            .surfaces
            .iter()
            .filter(|surface| {
                let shown = surface.rect.is_some()
                    || surface.visual.is_some()
                    || (overview_visible && surface.mapped)
                    || state.overlay_shows(surface.id)
                    || surface.captured;

                if shown || surface.lazy || !surface.mapped || surface.solid_pixel.is_some() {
                    return false;
                }

                let native = surface.native_scaled_image();
                let (width, height) = native.map_or((surface.image_w, surface.image_h), |image| {
                    (image.width, image.height)
                });
                let alpha =
                    surface.alpha && !(state.render.effects_enabled && surface.force_opaque);

                !self.core.canvas.texture_matches(
                    surface.id,
                    width.max(0) as u32,
                    height.max(0) as u32,
                    alpha,
                    native.is_some(),
                )
            })
            .map(|surface| surface.id)
            .collect();

        let upload = stilra_trace::profile::span!("upload");
        let mut uploads = self.core.canvas.uploads()?;

        if probe == Probe::Dependency {
            uploads.probe_dependency_wait()?;
        }

        self.core
            .capture
            .prepare(&mut uploads, state.capture.reads_frame())?;
        let mapped = |id| {
            state
                .surfaces
                .iter()
                .any(|surf| surf.id == id && surf.mapped)
        };

        let uses_lut = state.render.sdr_output.is_some() || color::cube(state).is_some();
        uploads.retain(|id| {
            (id == color::LUT && uses_lut)
                || (id == overview::CHROME_TEXTURE && overview_visible)
                || (!evicted.contains(&id)
                    && state.surfaces.iter().any(|surface| {
                        surface.id == id && surface.mapped && surface.solid_pixel.is_none()
                    }))
                || ghost::ghost_shown(state, id)
                || hdr::native_shown(state, id)
                || (id == cursor::TEXTURE && state.cursor.pass.is_some())
                || (id == super::banner::TEXTURE && super::banner::Texture::shown(state).is_some())
        });

        self.cursor.upload(state, &mut uploads)?;

        if state.render.output_color.is_none() {
            uploads.display_sprites(cursor::sdr_sprites(state).into_iter());
        }

        self.banner.upload(state, &mut uploads)?;
        self.color.upload(state, &mut uploads)?;
        self.overview.upload(state, &mut uploads)?;
        self.core.damage.retain(|id, _| mapped(*id));
        self.native.retain(mapped);
        ghost::upload_ghosts(state, &mut uploads)?;
        self.imports.purge(&state.surfaces);

        for surf in &state.surfaces {
            // Hidden workspaces defer uploads; windows sliding out of one still draw.
            let shown = surf.rect.is_some()
                || surf.visual.is_some()
                || (state.render.anim.overview.visible() && surf.mapped);

            if !shown || state.overlay_shows(surf.id) || super::lazy::without_texture(surf) {
                // A textured-only surface has no pixels to defer with: its commits go to
                // the texture now, so staging does not hold them while it is hidden.
                if surf.lazy && surf.mapped && !super::lazy::without_texture(surf) {
                    upload_commits(
                        &mut uploads,
                        &mut self.core.damage,
                        &mut self.shm_holds,
                        surf.id,
                    )?;
                }

                continue;
            }

            if surf.solid_pixel.is_some() {
                continue;
            }

            let alpha = surf.alpha && !(state.render.effects_enabled && surf.force_opaque);
            let damage = self.core.damage.get(&surf.id).map(|(_, damage)| damage);
            let repaint = self
                .native
                .upload(&mut uploads, surf, damage, &mut self.core.merged)?;

            // Client dma-bufs are sampled in place; nothing to upload.
            if self.imports.bind(&mut uploads, surf, alpha)? {
                self.core.damage.remove(&surf.id);
                continue;
            }

            let native = surf.native_scaled_image();
            let (width, height) = native.map_or((surf.image_w, surf.image_h), |image| {
                (image.width, image.height)
            });
            let bounds = Rect::new(0, 0, width, height);

            let size = (width as u32, height as u32);
            let fresh = super::lazy::texture(&mut uploads, surf.id, size, alpha, native.is_some())?;
            let pixels = native.map_or(&surf.pixels, |image| &image.pixels);

            if surf.lazy {
                upload_commits(
                    &mut uploads,
                    &mut self.core.damage,
                    &mut self.shm_holds,
                    surf.id,
                )?;
                continue;
            }

            if fresh || repaint {
                let mut upload = surfaces::upload_rects(surf.id, &[bounds], bounds);
                uploads.gpu_upload_boundary(0);
                pinned::write(&mut uploads, surf, bounds, pixels, width)?;
                surfaces::upload_routes(&mut upload, &mut uploads, surf.id);
                uploads.gpu_upload_boundary(surf.id);
            } else if let Some((_, damage)) = self.core.damage.get(&surf.id) {
                coalesce::coalesce(
                    damage.iter().map(|r| r.clip(bounds)),
                    coalesce::UPLOAD,
                    &mut self.core.merged,
                );

                if !self.core.merged.is_empty() {
                    let mut upload = surfaces::upload_rects(surf.id, &self.core.merged, bounds);
                    uploads.gpu_upload_boundary(0);

                    pinned::write_all(&mut uploads, surf, &self.core.merged, pixels, width)?;
                    surfaces::upload_routes(&mut upload, &mut uploads, surf.id);
                    uploads.gpu_upload_boundary(surf.id);
                }
            }

            if let Some((_, damage)) = self.core.damage.get_mut(&surf.id) {
                damage.clear();
            }
        }

        drop(upload);
        uploads.gpu_boundary("gpu-upload");
        let uploaded = prepared.as_ref().map(|_| monotonic_ns());
        let blur = stilra_trace::profile::span!("blur");
        let (backdrops, refiltered) = effects::prepare(state, &mut uploads, &mut self.caches)?;
        drop(blur);
        uploads.gpu_boundary("gpu-effects");

        if let (Some(prepared), Some(uploaded)) = (prepared, uploaded) {
            *prepared = (uploaded, monotonic_ns());
        }

        super::underlay::patch(state, &mut uploads, &backdrops, self.core.capture.area())?;
        wm_gpu::dumb::mirror_damage(
            &mut self.core.mirror,
            state.dirty.iter(),
            state.bounds(),
            &mut uploads,
        )?;

        Ok((
            record_and_submit(state, uploads, &backdrops, probe, job)?,
            refiltered,
        ))
    }
}

fn record_and_submit(
    state: &State,
    mut uploads: Uploads<'_>,
    backdrops: &effects::Backdrops,
    probe: Probe,
    job: u64,
) -> Result<OwnedFd> {
    let overview = overview::prepare(state, &mut uploads, backdrops)?;

    if let Some(output) = state
        .render
        .sdr_output
        .as_ref()
        .filter(|_| !state.mixed_hdr())
    {
        let damage = state
            .dirty
            .iter()
            .map(|r| r.clip(state.bounds()))
            .filter(|r| scene::visible(*r))
            .map(scene::area);
        let _submit = stilra_trace::profile::span!("submit", [state.seq.wrapping_add(1), 0, 0, 0]);
        return uploads.tuned_output(
            (color::LUT, &hdr::shader(&output.transform, true)),
            damage,
            |paint| {
                let _record = stilra_trace::profile::span!("record");
                overview.paint(state, paint, backdrops)?;
                probe.backdrop(paint, scene::area(state.bounds()))?;
                probe.before_submit(job);
                lost::check(lost::Point::Submit)
            },
            &super::display::sdr_shade(state),
            scene::indicator(state, false),
        );
    }

    // Beside an HDR output, SDR tuning reads the untuned scene image after the light pass.
    let mut paint = if state.render.sdr_output.is_some() {
        uploads.scene()?
    } else {
        uploads.paint()
    };
    let record = stilra_trace::profile::span!("record");
    overview.paint(state, &mut paint, backdrops)?;
    probe.backdrop(&mut paint, scene::area(state.bounds()))?;
    drop(record);
    lost::check(lost::Point::Submit)?;
    probe.before_submit(job);

    let _submit = stilra_trace::profile::span!("submit", [state.seq.wrapping_add(1), 0, 0, 0]);

    hdr::submit(state, paint)
}
