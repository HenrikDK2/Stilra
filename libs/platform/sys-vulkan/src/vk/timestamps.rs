use super::{
    Canvas, Device, Instance, Paint, Uploads, check, device_selection::SelectedDevice, ffi::*,
};
use std::{
    ffi::CStr,
    ptr::{null, null_mut},
    rc::Rc,
};

pub(super) const CALIBRATED: &CStr = c"VK_EXT_calibrated_timestamps";
const QUERIES: usize = 512;
const DEVICE: u32 = 0;
const MONOTONIC: u32 = 1;
const TOP_OF_PIPE: u32 = 1;
const BOTTOM_OF_PIPE: u32 = 0x2000;
const QUERY_RESULT_64_BIT: u32 = 1;

pub(super) struct Support {
    functions: TimestampFns,
    calibration: Option<CalibrationFns>,
    period: f64,
    wrap: i128,
}

impl Support {
    pub fn new(
        instance: &Instance,
        device: Handle,
        selected: &SelectedDevice,
        calibrated: bool,
    ) -> Option<Self> {
        let period = f64::from(selected.timestamp_period);

        if !(1..=64).contains(&selected.timestamp_bits) || !period.is_finite() || period <= 0.0 {
            return None;
        }

        let get = instance.functions.device_proc;
        Some(Self {
            functions: TimestampFns::load(get, device).ok()?,
            calibration: calibrated
                .then(|| CalibrationFns::load(get, device).ok())
                .flatten(),
            period,
            wrap: 1_i128 << selected.timestamp_bits,
        })
    }

    fn calibrate(&self, device: Handle) -> Option<([u64; 2], u64)> {
        let calibration = self.calibration.as_ref()?;
        let info = [DEVICE, MONOTONIC].map(|time_domain| CalibrationInfo {
            s_type: 1_000_184_000,
            time_domain,
            ..Default::default()
        });
        let mut ticks = [0; 2];
        let mut deviation = 0;
        // SAFETY: both domains were advertised and all output arrays contain two entries.
        let status = unsafe {
            (calibration.get)(device, 2, info.as_ptr(), ticks.as_mut_ptr(), &mut deviation)
        };

        (status == 0).then_some((ticks, deviation))
    }
}

impl Instance {
    pub(super) fn supports_calibration(&self, physical: Handle) -> bool {
        let Ok(domains) = TimeDomainFns::load(self.get, self.handle) else {
            return false;
        };

        // SAFETY: physical belongs to this instance. The array has space for count entries.
        unsafe {
            let mut count = 0;

            if (domains.get)(physical, &mut count, null_mut()) != 0 || count == 0 {
                return false;
            }

            let mut values = vec![0; count as usize];
            (domains.get)(physical, &mut count, values.as_mut_ptr()) == 0
                && values[..count as usize].contains(&DEVICE)
                && values[..count as usize].contains(&MONOTONIC)
        }
    }
}

/// GPU interval and its optional calibration to Linux monotonic time.
///
/// ```no_run
/// # fn read(canvas: &mut stilra_sys_vulkan::vk::Canvas) {
/// canvas.gpu_timings(|timing| println!("{}: {} ns", timing.stage, timing.duration_ns));
/// # }
/// ```
#[derive(Clone, Copy)]
pub struct GpuTiming {
    pub stage: &'static str,
    pub duration_ns: u64,
    pub start_ns: Option<u64>,
    pub uncertainty_ns: Option<u64>,
    pub calibrated: bool,
    pub surface: u32,
    pub start_tick: u64,
    pub end_tick: u64,
}

/// Host timing of a measured queue submission, in monotonic nanoseconds.
/// ```
/// # fn report(canvas: &stilra_sys_vulkan::vk::Canvas) {
/// if let Some(submit) = canvas.gpu_submit_timing() {
///     println!("queue call: {} ns", submit.queued_ns - submit.submit_ns);
/// }
/// # }
/// ```
#[derive(Clone, Copy, Default)]
pub struct GpuSubmitTiming {
    pub submit_ns: u64,
    pub queued_ns: u64,
    pub exported_ns: u64,
    pub export_ns: u64,
    pub dependencies: usize,
    pub probe_signal_bounds: Option<(u64, u64)>,
}

#[derive(Default)]
pub(super) struct SubmitDiagnostics {
    pub fence_check_ns: u64,
    pub submit_ns: u64,
    pub export_ns: u64,
}

pub(super) struct Queries {
    device: Rc<Device>,
    pool: Handle,
    stages: [(&'static str, u32); QUERIES],
    pub submitted_ns: u64,
    count: usize,
}

impl Queries {
    pub fn new(device: Rc<Device>) -> Option<Self> {
        let support = device.timestamps.as_ref()?;
        let info = QueryPoolInfo {
            s_type: 11,
            query_type: 2,
            query_count: QUERIES as u32,
            ..Default::default()
        };

        let mut pool = null_mut();
        // SAFETY: create a timestamp pool for a live device with timestamp support.
        let status = unsafe { (support.functions.create)(device.device, &info, null(), &mut pool) };
        check(status, "vkCreateQueryPool").ok()?;

        Some(Self {
            device,
            pool,
            stages: [("", 0); QUERIES],
            submitted_ns: 0,
            count: 0,
        })
    }

    pub fn begin(&mut self, command: Handle) {
        let support = self
            .device
            .timestamps
            .as_ref()
            .expect("queries exist only with support");

        // SAFETY: previous submission completed. Command records outside a render pass.
        unsafe {
            (support.functions.reset)(command, self.pool, 0, QUERIES as u32);
            (support.functions.stamp)(command, TOP_OF_PIPE, self.pool, 0);
        }

        self.count = 1;
    }

    pub fn mark(&mut self, command: Handle, stage: &'static str, surface: u32) {
        let limit = QUERIES - usize::from(stage != "gpu-output");

        if self.count == 0 || self.count >= limit {
            return;
        }

        let support = self
            .device
            .timestamps
            .as_ref()
            .expect("queries exist only with support");

        // SAFETY: count indexes an unset query in this command buffer's timestamp pool.
        unsafe { (support.functions.stamp)(command, BOTTOM_OF_PIPE, self.pool, self.count as u32) };
        self.stages[self.count] = (stage, surface);
        self.count += 1;
    }

    pub fn ready_to_read(&self) -> bool {
        self.count >= 2
    }

    pub fn read(&mut self, mut report: impl FnMut(GpuTiming)) {
        let support = self
            .device
            .timestamps
            .as_ref()
            .expect("queries exist only with support");
        let mut ticks = [0_u64; QUERIES];
        // SAFETY: each query writes one u64 to ticks. No WAIT flag is set.
        let status = unsafe {
            (support.functions.read)(
                self.device.device,
                self.pool,
                0,
                self.count as u32,
                size_of_val(&ticks),
                ticks.as_mut_ptr().cast(),
                8,
                QUERY_RESULT_64_BIT,
            )
        };

        if status != 0 {
            return;
        }

        let observed_ns = stilra_sys::time::monotonic_ns();
        let delta_ns = |delta: i128| (delta as f64 * support.period).round() as u64;
        let tick_delta =
            |pair: &[u64]| (i128::from(pair[1]) - i128::from(pair[0])).rem_euclid(support.wrap);
        let mut elapsed_ticks = 0;

        let duration = delta_ns(ticks[..self.count].windows(2).map(tick_delta).sum());
        let slack = observed_ns
            .saturating_sub(self.submitted_ns)
            .saturating_sub(duration);
        let calibration =
            support
                .calibrate(self.device.device)
                .and_then(|([device, cpu], deviation)| {
                    let half = support.wrap / 2;
                    let delta = (i128::from(ticks[0]) - i128::from(device) + half)
                        .rem_euclid(support.wrap)
                        - half;
                    let start = i128::from(cpu) + (delta as f64 * support.period).round() as i128;
                    Some((
                        u64::try_from(start).ok()?,
                        deviation.saturating_add(support.period.ceil() as u64),
                    ))
                });
        let (start, uncertainty) =
            calibration.unwrap_or((self.submitted_ns + slack / 2, slack.div_ceil(2)));

        for (index, pair) in ticks[..self.count].windows(2).enumerate() {
            let elapsed_ns = delta_ns(elapsed_ticks);
            elapsed_ticks += tick_delta(pair);
            let duration_ns = delta_ns(elapsed_ticks) - elapsed_ns;
            let (stage, surface) = self.stages[index + 1];
            report(GpuTiming {
                stage,
                duration_ns,
                start_ns: Some(start + elapsed_ns),
                uncertainty_ns: Some(uncertainty),
                calibrated: calibration.is_some(),
                surface,
                start_tick: pair[0],
                end_tick: pair[1],
            });
        }

        self.count = 0;
    }

    pub fn discard(&mut self) {
        self.count = 0;
    }
}

impl Drop for Queries {
    fn drop(&mut self) {
        let support = self
            .device
            .timestamps
            .as_ref()
            .expect("queries exist only with support");

        // SAFETY: Submission waits for its work before these queries are dropped.
        unsafe { (support.functions.destroy)(self.device.device, self.pool, null()) };
    }
}

impl Canvas {
    /// Time fence readiness, CPU submission and fence export for the next frame.
    pub fn start_submission_timing(&mut self) {
        self.slot.timing = Some(SubmitDiagnostics::default());
    }

    /// Stop timing and, if export was reached, return the fence check duration
    /// and the monotonic times before submission and before export, all in ns.
    pub fn take_submission_timing(&mut self) -> Option<(u64, u64, u64)> {
        let timing = self.slot.timing.take()?;
        let boundaries = (timing.fence_check_ns, timing.submit_ns, timing.export_ns);

        (timing.export_ns != 0).then_some(boundaries)
    }

    /// Configure GPU measurements for the next command recording.
    pub fn profile_gpu(&mut self, enabled: bool) {
        self.slot.profile_gpu(enabled);
    }

    /// Read ready intervals after a completion notification without waiting for the GPU.
    pub fn gpu_timings(&mut self, report: impl FnMut(GpuTiming)) {
        self.slot.gpu_timings(report);
    }

    /// Host timing for the last submitted frame if detailed measurement was active.
    pub fn gpu_submit_timing(&self) -> Option<GpuSubmitTiming> {
        self.slot.gpu_submit_timing()
    }

    /// Also measure host submission and retain pending dependency fences for inspection.
    pub fn profile_gpu_jobs(&mut self, enabled: bool) {
        self.dmabufs.profile = enabled;
        self.slot.profile_gpu_jobs(enabled);
    }
}

impl Uploads<'_> {
    /// End the current measured GPU interval at this position in the command stream.
    pub fn gpu_boundary(&mut self, stage: &'static str) {
        self.canvas.slot.gpu_boundary(stage);
    }

    /// End an upload interval attributable to a surface.
    pub fn gpu_upload_boundary(&mut self, surface: u32) {
        let stage = if surface == 0 {
            "gpu-upload"
        } else {
            "gpu-upload-surface"
        };
        self.canvas.slot.gpu_surface_boundary(stage, surface);
    }
}

impl Paint<'_> {
    /// End a scene interval, optionally attributing it to a surface.
    pub fn gpu_boundary(&mut self, stage: &'static str, surface: u32) {
        self.canvas.slot.gpu_surface_boundary(stage, surface);
    }
}
