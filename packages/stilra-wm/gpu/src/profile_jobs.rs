use crate::Renderer;
use std::os::fd::BorrowedFd;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use stilra_sys::time::monotonic_ns;
use stilra_sys_vulkan_api::vk::{GpuTiming, PipelineTiming};
use stilra_trace::profile;

const HEAP_INTERVAL_NS: u64 = 100_000_000;
static NEXT_SUBMIT: AtomicU64 = AtomicU64::new(1);

pub struct Deep;

/// Deep GPU evidence switched on at run time by `stilra-profile start --gpu` or the profile key.
static RUNTIME: AtomicBool = AtomicBool::new(false);

pub fn set_runtime(enabled: bool) {
    RUNTIME.store(enabled, Ordering::Relaxed);
}

pub fn runtime() -> bool {
    RUNTIME.load(Ordering::Relaxed)
}

#[derive(Clone, Copy)]
pub struct Job {
    pub id: u64,
    frame: u64,
    site: u64,
}

impl Job {
    /// The job of frame `sequence + 1`, composed through the SDR output stage,
    /// the HDR output colour stage, or neither.
    pub fn new(sequence: u64, sdr_output: bool, output_color: bool) -> Self {
        Self {
            id: NEXT_SUBMIT.fetch_add(1, Ordering::Relaxed),
            frame: sequence.wrapping_add(1),
            site: if sdr_output {
                1
            } else if output_color {
                3
            } else {
                2
            },
        }
    }

    pub fn pass(self, timing: GpuTiming) {
        let stage = match timing.stage {
            "gpu-upload" => 1,
            "gpu-upload-surface" => 2,
            "gpu-effects" => 3,
            "gpu-backdrop" => 4,
            "gpu-blur-downsample" => 5,
            "gpu-blur-horizontal" => 6,
            "gpu-blur-vertical" => 7,
            "gpu-scene" => 8,
            "gpu-scene-surface" => 9,
            "gpu-sdr-scene" => 10,
            "gpu-hdr-scene" => 11,
            "gpu-hdr-light" => 12,
            "gpu-hdr-code" => 13,
            "gpu-display-overlay" => 14,
            "gpu-capture-readback" => 15,
            "gpu-output" => 16,
            "gpu-test-backdrop" => 17,
            "gpu-dmabuf-color" => 18,
            _ => 0,
        };

        let pass = (stage << 32) | u64::from(timing.surface);

        if let (true, Some(start), Some(uncertainty)) =
            (timing.calibrated, timing.start_ns, timing.uncertainty_ns)
        {
            profile::interval(
                "gpu-job-pass-clock",
                start,
                timing.duration_ns,
                [
                    self.id,
                    pass,
                    uncertainty.saturating_add(1),
                    timing.duration_ns,
                ],
            );
        } else {
            profile::interval(
                "gpu-job-pass",
                monotonic_ns(),
                timing.duration_ns,
                [self.id, pass, timing.start_tick, timing.end_tick],
            );
        }
    }
}

pub fn pipeline(timing: PipelineTiming) {
    let (name, args) = if let Some((hit, format, modifier)) = timing.cache {
        (
            "gpu-pipeline-cache",
            [timing.context, u64::from(hit), u64::from(format), modifier],
        )
    } else {
        ("gpu-pipeline-create", [timing.context, 0, 0, 0])
    };

    profile::interval(name, timing.start_ns, timing.duration_ns, args);
}

impl<C: stilra_sys_vulkan_api::vk::RenderCanvas> Renderer<C> {
    pub fn profile_allocation(&self, job: Job, bytes: usize) {
        profile::instant!("gpu-job-allocation", [job.id, bytes as u64, 0, 0]);
        self.sample_job_heaps(job);
    }

    pub fn sample_job_heaps(&self, job: Job) {
        for heap in self.canvas.heap_memory() {
            profile::instant!(
                "gpu-job-memory",
                [job.id, u64::from(heap.index), heap.usage, heap.budget]
            );
        }
    }

    pub fn submitted_job(&mut self, job: Job) {
        let Some(timing) = self.canvas.gpu_submit_timing() else {
            return;
        };

        profile::interval(
            "gpu-job-submit",
            timing.submit_ns,
            timing.queued_ns - timing.submit_ns,
            [job.id, job.frame, job.site, timing.dependencies as u64],
        );
        profile::interval(
            "gpu-job-export",
            timing.export_ns,
            timing.exported_ns - timing.export_ns,
            [job.id, 0, 0, 0],
        );

        if let Some((before, after)) = timing.probe_signal_bounds {
            profile::interval(
                "gpu-job-test-dependency",
                timing.queued_ns,
                before - timing.queued_ns,
                [job.id, before, after, 1],
            );
        }

        self.profile_job = Some(job);
    }

    pub fn job_fence_wake(&mut self, fd: BorrowedFd<'_>) {
        let Some(job) = self.profile_job else {
            return;
        };

        let wake = monotonic_ns();
        let signal = C::fence_signal_ns(fd).filter(|signal| *signal <= wake);
        profile::interval(
            "gpu-job-fence",
            wake,
            0,
            [job.id, signal.unwrap_or(0), 0, 0],
        );

        self.canvas
            .gpu_dependencies(|surface, stage, observed, signal| {
                let signal = signal.filter(|signal| *signal <= wake);
                profile::interval(
                    "gpu-job-dependency",
                    observed,
                    signal.unwrap_or(observed).saturating_sub(observed),
                    [
                        job.id,
                        u64::from(surface),
                        signal.unwrap_or(0),
                        u64::from(stage),
                    ],
                );
            });

        if self
            .profile_heap_sample
            .is_none_or(|last| wake - last >= HEAP_INTERVAL_NS)
        {
            self.sample_job_heaps(job);
            self.profile_heap_sample = Some(wake);
        }
    }
}

impl<C: stilra_sys_vulkan_api::vk::RenderCanvas> Renderer<C> {
    /// Composition submit ID for a successful GPU primary present.
    pub fn profile_submit_id(&self) -> Option<u64> {
        self.profile_job.filter(|_| !self.direct).map(|job| job.id)
    }

    /// Publishes the GPU timings of the profiled frame once the device reports them.
    pub fn publish_gpu_profile(&mut self) {
        let Some(frame) = self.profile_frame else {
            return;
        };

        let mut ready = false;
        let job = self.profile_job;
        self.canvas.gpu_timings(|timing| {
            ready = true;

            if let Some(job) = job {
                job.pass(timing);
            }

            if let Some(start) = timing.start_ns {
                let uncertainty = timing.uncertainty_ns.unwrap_or(0);
                let alignment = u64::from(timing.calibrated);
                let args = [
                    frame,
                    timing.duration_ns,
                    uncertainty,
                    if timing.surface == 0 {
                        alignment
                    } else {
                        u64::from(timing.surface)
                    },
                ];
                stilra_trace::profile::interval(timing.stage, start, timing.duration_ns, args);

                if timing.stage == "gpu-output" {
                    stilra_trace::profile::instant!(
                        "gpu-done",
                        [frame, start + timing.duration_ns, uncertainty, alignment]
                    );
                }
            }
        });

        if ready {
            self.profile_frame = None;
        }
    }
}
