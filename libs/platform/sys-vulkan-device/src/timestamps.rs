use super::{Device, Instance, check, device_selection::SelectedDevice, ffi::*};
use std::{
    ffi::CStr,
    ptr::{null, null_mut},
    rc::Rc,
};

mod calibration;

pub const CALIBRATED: &CStr = c"VK_EXT_calibrated_timestamps";
const QUERIES: usize = 512;
const DEVICE: u32 = 0;
const MONOTONIC: u32 = 1;
const TOP_OF_PIPE: u32 = 1;
const BOTTOM_OF_PIPE: u32 = 0x2000;
const QUERY_RESULT_64_BIT: u32 = 1;

pub struct Support {
    functions: TimestampFns,
    calibration: Option<CalibrationFns>,
    period: f64,
    wrap: i128,
}

impl Support {
    /// # Safety
    ///
    /// `device` must be a live device of `instance`.
    pub unsafe fn new(
        instance: &Instance,
        device: Handle,
        selected: &SelectedDevice,
        calibrated: bool,
    ) -> Option<Self> {
        let period = f64::from(selected.timestamp_period);

        if !(1..=64).contains(&selected.timestamp_bits) || !period.is_finite() || period <= 0.0 {
            return None;
        }

        let get = instance.functions().device_proc;
        Some(Self {
            // SAFETY: upheld by the caller.
            functions: unsafe { TimestampFns::load(get, device) }.ok()?,
            calibration: calibrated
                // SAFETY: as above.
                .then(|| unsafe { CalibrationFns::load(get, device) }.ok())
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

/// # Safety
///
/// `physical` must belong to `instance`.
pub unsafe fn supports_calibration(instance: &Instance, physical: Handle) -> bool {
    // SAFETY: the instance's own lookup and handle.
    let loaded = unsafe { TimeDomainFns::load(instance.get(), instance.handle()) };
    let Ok(domains) = loaded else {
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

pub use stilra_sys_vulkan_api::vk::{GpuSubmitTiming, GpuTiming};

#[derive(Default)]
pub struct SubmitDiagnostics {
    pub fence_check_ns: u64,
    pub submit_ns: u64,
    pub export_ns: u64,
}

pub struct Queries {
    device: Rc<Device>,
    pool: Handle,
    stages: [(&'static str, u32); QUERIES],
    pub submitted_ns: u64,
    count: usize,
    /// Query slots needing `vkCmdResetQueryPool` before next use (all slots on first use).
    reset_count: u32,
    /// Cached `([device_tick, cpu_ns], deviation)` from `vkGetCalibratedTimestampsEXT`.
    last_calibration: Option<([u64; 2], u64)>,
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
            reset_count: QUERIES as u32,
            last_calibration: None,
        })
    }

    /// # Safety
    ///
    /// `command` must be a recording command buffer of the queries' device, outside a render pass.
    pub unsafe fn begin(&mut self, command: Handle) {
        let support = self
            .device
            .timestamps
            .as_ref()
            .expect("queries exist only with support");
        let to_reset = next_reset_count(&mut self.reset_count, self.count);

        // SAFETY: previous submission completed. Command records outside a render pass.
        unsafe {
            (support.functions.reset)(command, self.pool, 0, to_reset);
            (support.functions.stamp)(command, TOP_OF_PIPE, self.pool, 0);
        }

        self.count = 1;
    }

    /// # Safety
    ///
    /// `command` must be the recording command buffer given to [`Self::begin`].
    pub unsafe fn mark(&mut self, command: Handle, stage: &'static str, surface: u32) {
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
        let calibration = calibration::resolve(
            &mut self.last_calibration,
            ticks[0],
            (support.period, support.wrap),
            (self.submitted_ns, observed_ns),
            || support.calibrate(self.device.device),
        );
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

        self.reset_count = (self.count as u32).max(1);
        self.count = 0;
    }

    pub fn discard(&mut self) {
        self.reset_count = self.reset_count.max(self.count as u32);
        self.count = 0;
    }
}

fn next_reset_count(reset_count: &mut u32, written: usize) -> u32 {
    let to_reset = (*reset_count).max(written as u32).max(1);
    *reset_count = to_reset;
    to_reset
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

#[cfg(test)]
mod tests;
