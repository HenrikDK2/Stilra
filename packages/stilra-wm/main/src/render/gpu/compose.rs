use crate::commit::lazy::LazyStateOps as _;
use crate::commit::scaled::snapshot::ScaledSnapshotStateOps as _;
use crate::commit::scaled::snapshot::ScaledSnapshotSurfaceOps as _;
use crate::diagnostics::frames::DiagnosticsFramesState as _;
use crate::profile::motion::ProfileMotionState as _;
use crate::render::gpu::capture::CaptureStateOps as _;
use crate::render::overview::chrome::OverviewChromeState as _;
use crate::render::views::frame::ViewsFrameState as _;
mod downscale;
mod surface;

use super::Renderer;
use super::color;
use super::cursor;
use super::effects;
use super::ghost;
use super::hdr;
use super::hdr_scene;
use super::lost;
use super::overview;
use super::profile_jobs::Job;
use super::profile_jobs::{self};
use super::profile_probe::Probe;
use super::scene;
use crate::output::output_scale::mixed_hdr;

use crate::diagnostics::Frames;
use crate::diagnostics::VulkanStages;
use crate::state::State;
use crate::state::Surface;
use std::io::Result;
use std::os::fd::OwnedFd;
use stilra_sys::time::monotonic_ns;
use stilra_sys_vulkan::vk::HdrSceneParams;
use stilra_sys_vulkan::vk::Uploads;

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

        let job = (profiling && self.core.profile_deep()).then(|| {
            Job::new(
                state.clock.seq,
                state.render.sdr_output.is_some(),
                state.render.output_color.is_some(),
            )
        });
        self.core.canvas.profile_gpu(profiling);
        self.core.canvas.profile_gpu_jobs(job.is_some());
        self.core.profile_job = None;
        self.core.profile_frame = profiling.then(|| state.clock.seq.wrapping_add(1));
        let warning_start = Frames::start(state.clock.presentation);
        let start = warning_start;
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
        }

        if result.is_ok() {
            state.release_uploaded_pixels(self);
            state.retire_shm_copies(self);
        } else {
            self.overview.forget();
        }

        if result.is_ok() && self.core.canvas.has_transient_uploads() {
            self.core.staging.submitted();
        }

        result
    }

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

        let park = self
            .retention
            .prepare(state, &self.core.canvas, &self.shm_holds)
            .and_then(|index| {
                let surface = &state.surfaces[index];
                if self.takes_commits(surface) {
                    self.retention.preserve(surface.id);
                    return None;
                }
                Some(index)
            });

        let upload = stilra_trace::profile::span!("upload");
        let mut uploads = self.core.canvas.uploads()?;
        let hdr_params = hdr_scene::params_if_active(state);
        uploads.set_hdr_scene(hdr_params)?;

        if probe == Probe::Dependency {
            uploads.probe_dependency_wait()?;
        }

        self.core
            .capture
            .prepare(&mut uploads, state.gpu_capture_planes())?;
        let mapped = |id| self.retention.texture(id).is_some();

        uploads.retain(self.retention.for_frame(state));

        self.cursor.upload(&state.pointer.cursor, &mut uploads)?;

        if state.render.output_color.is_none() {
            uploads.display_sprites(cursor::sdr_sprites(state).into_iter());
        }

        super::banner::upload(&mut self.banner, state, &mut uploads)?;
        color::upload(&mut self.color, state, &mut uploads)?;
        self.overview.upload(state, &mut uploads)?;
        self.core.damage.retain(|id, _| mapped(*id));
        self.native.retain(mapped);
        ghost::upload_ghosts(state, &mut uploads)?;
        let now = monotonic_ns();
        self.imports.purge(state, now);
        super::shm_holds::purge_idle(&mut self.shm_holds, state, now);
        self.overview.release(&mut uploads);

        let mut parts = surface::Parts {
            damage: &mut self.core.damage,
            merged: &mut self.core.merged,
            holds: &mut self.shm_holds,
            native: &mut self.native,
            imports: &mut self.imports,
        };

        let mut seeded = None;
        for (index, surf) in state.surfaces.iter().enumerate() {
            if seeded.is_none()
                && let Some(place) = state.snapshot_target(surf)
                && !parts.holds.holds(surf.id)
            {
                parts.seed_snapshot(&mut uploads, surf, place)?;
                seeded = Some((index, place));
            } else {
                parts.upload(&mut uploads, state, surf)?;
            }
        }

        drop(upload);
        uploads.gpu_boundary("gpu-upload");
        let uploaded = prepared.as_ref().map(|_| monotonic_ns());
        let blur = stilra_trace::profile::span!("blur");
        let (backdrops, refiltered) =
            effects::prepare_for_frame(state, hdr_params, &mut uploads, &mut self.caches)?;
        drop(blur);
        uploads.gpu_boundary("gpu-effects");

        if let (Some(prepared), Some(uploaded)) = (prepared, uploaded) {
            *prepared = (uploaded, monotonic_ns());
        }

        let readback = self.core.capture.area();
        super::underlay::patch(state, &mut uploads, &backdrops, readback)?;
        wm_gpu::dumb::mirror_damage(
            &mut self.core.mirror,
            state.dirty.iter(),
            state.drawn_area(),
            &mut uploads,
        )?;

        let overview = overview::prepare(
            state,
            &mut uploads,
            &backdrops,
            readback,
            &mut self.overview,
        )?;
        let fence = record_and_submit(
            state,
            uploads,
            SubmitFrame {
                hdr_params,
                backdrops: &backdrops,
                overview: &overview,
                probe,
                job,
            },
        )?;
        self.caches.recycle(backdrops);
        self.finish_snapshots(state, seeded, park);
        Ok((fence, refiltered))
    }

    fn finish_snapshots(
        &mut self,
        state: &mut State,
        seeded: Option<(usize, crate::scale::surface::Placement)>,
        park: Option<usize>,
    ) {
        if let Some((index, place)) = seeded {
            let surface = &mut state.surfaces[index];
            let size = (place.physical.0 as u32, place.physical.1 as u32);
            if self.core.canvas.downscale_target_matches(surface.id, size) {
                surface.adopt_snapshot_target(place);
            }
        }

        if let Some(index) = park
            && let Err(error) = self.retention.start_snapshot(state, index)
        {
            stilra_log::warn!("renderer", "cannot schedule hidden snapshot: {error}");
        }
    }
}

struct SubmitFrame<'a> {
    hdr_params: Option<HdrSceneParams>,
    backdrops: &'a effects::Backdrops,
    overview: &'a overview::Frame,
    probe: Probe,
    job: u64,
}

fn record_and_submit(
    state: &State,
    uploads: Uploads<'_>,
    frame: SubmitFrame<'_>,
) -> Result<OwnedFd> {
    let SubmitFrame {
        hdr_params,
        backdrops,
        overview,
        probe,
        job,
    } = frame;
    if let Some(params) = hdr_params {
        let mut paint = uploads.hdr_scene(params)?;
        let record = stilra_trace::profile::span!("record");
        overview.paint(state, &mut paint, backdrops)?;
        probe.backdrop(&mut paint, scene::area(state.drawn_area()))?;
        drop(record);
        lost::check(lost::Point::Submit)?;
        probe.before_submit(job);

        let _submit =
            stilra_trace::profile::span!("submit", [state.clock.seq.wrapping_add(1), 0, 0, 0]);
        return hdr_scene::submit(state, paint);
    }

    if let Some(output) = state
        .render
        .sdr_output
        .as_ref()
        .filter(|_| !mixed_hdr(state))
    {
        let damage = state
            .dirty
            .iter()
            .map(|r| r.clip(state.drawn_area()))
            .filter(|r| scene::visible(*r))
            .map(scene::area);
        let _submit =
            stilra_trace::profile::span!("submit", [state.clock.seq.wrapping_add(1), 0, 0, 0]);
        return uploads.tuned_output(
            (color::SDR_LUT, &hdr::shader(&output.transform, true)),
            damage,
            |paint| {
                let _record = stilra_trace::profile::span!("record");
                overview.paint(state, paint, backdrops)?;
                probe.backdrop(paint, scene::area(state.drawn_area()))?;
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
        uploads.paint()?
    };
    let record = stilra_trace::profile::span!("record");
    overview.paint(state, &mut paint, backdrops)?;
    probe.backdrop(&mut paint, scene::area(state.drawn_area()))?;
    drop(record);
    lost::check(lost::Point::Submit)?;
    probe.before_submit(job);

    let _submit =
        stilra_trace::profile::span!("submit", [state.clock.seq.wrapping_add(1), 0, 0, 0]);

    hdr::submit(state, paint)
}
