pub mod submit;
use crate::dmabuf::retention::ImportsRetention as _;
use crate::shm_holds::GpuShmHoldsNearState;
use submit::SubmitFrame;
use submit::record_and_submit;
use wm_commit_intake::snapshot::ScaledSnapshotStateOps as _;
use wm_commit_intake::snapshot::ScaledSnapshotSurfaceOps as _;
use wm_commit_pixels::lazy::LazyStateOps as _;
use wm_commit_pixels::lazy::LazySurfaceOps as _;
use wm_commit_pixels::lazy::renderer::GpuLazyRenderer;
use wm_gpu_scene::overview::OverviewLayers as _;
use wm_gpu_scene::retention::RetentionFrame as _;
use wm_gpu_scene::retention::snapshot::RetentionSnapshot as _;
use wm_ops_base::diagnostics::frames::DiagnosticsFramesState as _;
use wm_ops_base::profile::motion::ProfileMotionState as _;
use wm_render::gpu_capture::CaptureStateOps as _;
use wm_render::overview::chrome::OverviewChromeState as _;
use wm_render::views::frame::ViewsFrameState as _;
pub mod downscale;
pub mod surface;

use crate::lost;
use wm_compose::gpu_ghost as ghost;
use wm_gpu::profile_jobs::Job;
use wm_gpu::profile_jobs::{self};
use wm_gpu::profile_probe::Probe;
use wm_gpu_paint::color;
use wm_gpu_scene::cursor;
use wm_gpu_scene::effects;
use wm_gpu_scene::hdr;
use wm_gpu_scene::hdr_scene;
use wm_gpu_scene::overview;
use wm_gpu_scene::scene;
use wm_state::GpuRenderer as Renderer;

use std::io::Result;
use std::os::fd::OwnedFd;
use stilra_sys::time::monotonic_ns;
use stilra_sys_vulkan_canvas::HdrSceneParams;
use stilra_sys_vulkan_canvas::Uploads;
use wm_ops_base::diagnostics::frames::Frames;
use wm_ops_base::diagnostics::frames::VulkanStages;
use wm_state::State;

/// Draws a composed frame.
pub trait GpuCompose {
    /// Records and submits a frame; returns its fence and how many backdrop rects it filtered.
    fn draw(&mut self, state: &mut State) -> Result<(OwnedFd, usize)>;
    fn draw_scene(
        &mut self,
        state: &mut State,
        prepared: Option<&mut (u64, u64)>,
        probe: Probe,
        job: u64,
    ) -> Result<(OwnedFd, usize)>;
    fn finish_snapshots(
        &mut self,
        state: &mut State,
        seeded: Option<(usize, wm_output::scale::surface::Placement)>,
        park: Option<usize>,
    );
}

impl GpuCompose for Renderer {
    /// Records and submits a frame; returns its fence and how many backdrop rects it filtered.
    fn draw(&mut self, state: &mut State) -> Result<(OwnedFd, usize)> {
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
                stilra_sys_vulkan_canvas::profile_pipelines(job.id, profile_jobs::pipeline, || {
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
            uploads.display_sprites(cursor::sdr_sprites(state).into_iter().map(Into::into));
        }

        wm_gpu_paint::banner::upload(&mut self.banner, state, &mut uploads)?;
        color::upload(&mut self.color, state, &mut uploads)?;
        self.overview.upload(state, &mut uploads)?;
        self.core.damage.retain(|id, _| mapped(*id));
        self.native.retain(mapped);
        ghost::upload_ghosts(state, &mut uploads)?;
        let now = monotonic_ns();
        self.imports.purge(state, now);
        crate::shm_holds::purge_idle(&mut self.shm_holds, state, now);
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
                && let Some(place) = seed_target(state, surf)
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
        crate::underlay::patch(state, &mut uploads, &backdrops, readback)?;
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
        seeded: Option<(usize, wm_output::scale::surface::Placement)>,
        park: Option<usize>,
    ) {
        if let Some((index, place)) = seeded {
            let surface = &mut state.surfaces[index];
            let size = (place.physical.0 as u32, place.physical.1 as u32);
            if self.core.canvas.downscale_target_matches(surface.id, size) {
                surface.adopt_snapshot_target(place);
                surface.enter_lazy();
            }
        }

        if let Some(index) = park
            && let Err(error) = self.retention.start_snapshot(state, index)
        {
            stilra_log::warn!("renderer", "cannot schedule hidden snapshot: {error}");
        }
    }
}

/// Where `surf`'s physical snapshot can seed its render target, if the texture gate lets it.
pub fn seed_target(
    state: &State,
    surf: &wm_state::Surface,
) -> Option<wm_output::scale::surface::Placement> {
    let place = state.snapshot_target(surf)?;
    (state.texture_gate_with_upload(surf, true) == 0).then_some(place)
}
