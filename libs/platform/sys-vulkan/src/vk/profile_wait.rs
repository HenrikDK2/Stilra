//! Private journey probe: submit a Vulkan wait before its host signal.
use super::ffi::*;
use super::{Device, GpuSubmitTiming, Uploads, check};
use std::io::{Error, Result};
use std::ptr::{from_ref, null, null_mut};
use std::rc::Rc;
use stilra_sys::time::monotonic_ns;

const TOP_OF_PIPE: u32 = 1;
const TIMELINE: u32 = 1;
const WAIT_NS: u64 = 2_000_000;

pub(super) struct ProbeWait {
    device: Rc<Device>,
    semaphore: Handle,
}

pub(super) struct WaitInfo {
    semaphores: Vec<Handle>,
    stages: Vec<u32>,
    values: Vec<u64>,
    timeline: TimelineSubmitInfo,
}

impl ProbeWait {
    pub fn new(device: Rc<Device>) -> Result<Self> {
        if device.profile_timeline.is_none() {
            return Err(Error::other(
                "Vulkan timeline unavailable for profiler journey",
            ));
        }

        let semaphore_type = SemaphoreTypeInfo {
            semaphore_type: TIMELINE,
            ..Default::default()
        };

        let info = SemaphoreCreateInfo {
            p_next: from_ref(&semaphore_type).cast(),
            ..Default::default()
        };

        let mut semaphore = null_mut();

        // SAFETY: the live device enabled timeline semaphores and owns the created object.
        unsafe {
            check(
                (device.functions.semaphore)(device.device, &info, null(), &mut semaphore),
                "vkCreateSemaphore",
            )?;
        }

        Ok(Self { device, semaphore })
    }

    pub fn wait_info(&self, waits: &[Handle], stages: &[u32]) -> WaitInfo {
        let mut semaphores = Vec::with_capacity(waits.len() + 1);
        semaphores.extend_from_slice(waits);
        semaphores.push(self.semaphore);
        let mut stage_list = Vec::with_capacity(stages.len() + 1);
        stage_list.extend_from_slice(stages);
        stage_list.push(TOP_OF_PIPE);
        let mut values = vec![0; waits.len() + 1];
        values[waits.len()] = 1;

        WaitInfo {
            semaphores,
            stages: stage_list,
            values,
            timeline: TimelineSubmitInfo::default(),
        }
    }

    pub fn signal(&self, timing: Option<&mut GpuSubmitTiming>) -> Result<()> {
        let queued_ns = timing
            .as_ref()
            .map_or_else(monotonic_ns, |timing| timing.queued_ns);

        while monotonic_ns() - queued_ns < WAIT_NS {
            std::hint::spin_loop();
        }

        let info = SemaphoreSignalInfo {
            semaphore: self.semaphore,
            value: 1,
            ..Default::default()
        };

        let before = monotonic_ns();
        let functions = self
            .device
            .profile_timeline
            .as_ref()
            .expect("only a device with a timeline is probed");

        // SAFETY: one host signal advances this live semaphore from zero to one.
        unsafe {
            check(
                (functions.signal)(self.device.device, &info),
                "vkSignalSemaphore",
            )?;
        }

        if let Some(timing) = timing {
            timing.probe_signal_bounds = Some((before, monotonic_ns()));
        }

        Ok(())
    }
}

impl WaitInfo {
    pub fn attach(&mut self, submit: &mut SubmitInfo) {
        static BINARY_SIGNAL_VALUE: u64 = 0;
        self.timeline.wait_count = self.values.len() as u32;
        self.timeline.waits = self.values.as_ptr();
        self.timeline.signal_count = 1;
        self.timeline.signals = &BINARY_SIGNAL_VALUE;
        submit.p_next = from_ref(&self.timeline).cast();
        submit.wait_semaphore_count = self.timeline.wait_count;
        submit.p_wait_semaphores = self.semaphores.as_ptr();
        submit.p_wait_dst_stage_mask = self.stages.as_ptr();
    }
}

impl Drop for ProbeWait {
    fn drop(&mut self) {
        // SAFETY: the owning submission has either drained the wait or never submitted it.
        unsafe {
            (self.device.functions.drop_semaphore)(self.device.device, self.semaphore, null());
        }
    }
}

impl Uploads<'_> {
    /// Delay this private test frame with a host-signaled Vulkan semaphore.
    /// ```
    /// # fn probe(uploads: &mut stilra_sys_vulkan::vk::Uploads<'_>) -> std::io::Result<()> {
    /// uploads.probe_dependency_wait()?;
    /// # Ok(()) }
    /// ```
    pub fn probe_dependency_wait(&mut self) -> Result<()> {
        let device = self.canvas.target.graphics.device.clone();
        self.canvas.slot.probe_wait = Some(ProbeWait::new(device)?);

        Ok(())
    }
}
