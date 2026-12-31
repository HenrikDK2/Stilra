use super::ffi::*;
use super::profile_wait::ProbeWait;
use super::result::export_sync_file;
use super::timestamps::{GpuSubmitTiming, GpuTiming, Queries, SubmitDiagnostics};
use super::{QuadPipelines, SEMAPHORE_HANDLE_SYNC_FD, check, leak};
use std::io::{Error, Result};
use std::os::fd::OwnedFd;
use std::ptr::{from_ref, null, null_mut};
use std::rc::Rc;

/// `VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT`.
const USAGE_ONE_TIME_SUBMIT: u32 = 0x1;

mod access;
mod completion;

/// Resources a timed-out synchronous transfer may still read or write: a download's
/// texture and destination, or a dump's staging buffer.
type PendingRead = dyn std::any::Any;

#[derive(PartialEq, Eq)]
enum FenceState {
    Idle,
    Submitted,
    Confirmed,
}

/// Reuses one command buffer once the event loop consumes its sync_file.
pub struct Submission {
    graphics: Rc<QuadPipelines>,
    /// Pool owning only `command`; reset as a whole before each recording.
    pool: Handle,
    pub(crate) command: Handle,
    /// Signals when the last submission completes.
    fence: Handle,
    /// Signaled by each submission and exported as its sync_file.
    semaphore: Handle,
    state: FenceState,
    pub timing: Option<SubmitDiagnostics>,
    queries: Option<Queries>,
    profile_gpu: bool,
    job_timing: Option<GpuSubmitTiming>,
    pub(crate) probe_wait: Option<ProbeWait>,
    /// A failed synchronous download can still use its source and destination.
    pub(crate) unfinished_read: Option<Box<PendingRead>>,
    pub(crate) retired_outputs: std::cell::RefCell<Vec<Box<PendingRead>>>,
    /// The command buffer is between `begin` and `submit`.
    recording: bool,
    /// A failed export leaves the binary semaphore signalled after completion.
    replace_signal: bool,
}

impl Submission {
    /// Creates the command buffer and its sync objects on the pipelines' device.
    pub fn new(graphics: Rc<QuadPipelines>) -> Result<Self> {
        let mut slot = Self {
            graphics,
            pool: null_mut(),
            command: null_mut(),
            fence: null_mut(),
            semaphore: null_mut(),
            state: FenceState::Idle,
            recording: false,
            retired_outputs: Default::default(),
            replace_signal: false,
            timing: None,
            queries: None,
            profile_gpu: false,
            job_timing: None,
            probe_wait: None,
            unfinished_read: None,
        };

        slot.allocate()?;

        Ok(slot)
    }

    /// Creates the pool, command buffer, fence and exportable semaphore.
    /// Handles stay null after a failure so `Drop` releases only what exists.
    fn allocate(&mut self) -> Result<()> {
        let dev = &self.graphics.device;
        let pool = CommandPoolCreateInfo {
            queue_family_index: dev.family(),
            ..Default::default()
        };

        // SAFETY: all children belong to this graphics queue family and are retained by the slot.
        unsafe {
            check(
                (dev.functions().pool)(dev.device(), &pool, null(), &mut self.pool),
                "vkCreateCommandPool",
            )?;
            let buffer = CommandBufferAllocateInfo {
                command_pool: self.pool,
                command_buffer_count: 1,
                ..Default::default()
            };

            check(
                (dev.functions().allocate)(dev.device(), &buffer, &mut self.command),
                "vkAllocateCommandBuffers",
            )?;
            check(
                (dev.functions().fence)(
                    dev.device(),
                    &FenceCreateInfo::default(),
                    null(),
                    &mut self.fence,
                ),
                "vkCreateFence",
            )?;
        }

        self.replace_semaphore()?;
        Ok(())
    }

    /// Starts recording. Fails while the previous submission is still running.
    pub fn begin(&mut self) -> Result<()> {
        let dev = &self.graphics.device;

        // SAFETY: reset pool and fence only after the previous submission completes.
        unsafe {
            if self.queued() {
                if !self.confirmed() {
                    let check_started = self
                        .timing
                        .as_ref()
                        .map(|_| stilra_sys::time::monotonic_ns());
                    let status = (dev.functions().status)(dev.device(), self.fence);

                    if let (Some(timing), Some(started)) = (&mut self.timing, check_started) {
                        timing.fence_check_ns = stilra_sys::time::monotonic_ns() - started;
                    }

                    check(status, "graphics fence pending")?;
                }

                check(
                    (dev.functions().reset)(dev.device(), 1, &self.fence),
                    "vkResetFences",
                )?;
                self.retired_outputs.get_mut().clear();
                self.unfinished_read = None;
                self.state = FenceState::Idle;
            }

            if self.replace_signal {
                self.replace_semaphore()?;
            }

            self.recording = false;
            let dev = &self.graphics.device;
            check(
                (self.graphics.functions.reset_pool)(dev.device(), self.pool, 0),
                "vkResetCommandPool",
            )?;
            let begin = CommandBufferBeginInfo {
                flags: USAGE_ONE_TIME_SUBMIT,
                ..Default::default()
            };

            check(
                (dev.functions().begin)(self.command, &begin),
                "vkBeginCommandBuffer",
            )?;
        }

        self.recording = true;

        self.probe_wait = None;

        if self.profile_gpu {
            if let Some(queries) = &mut self.queries {
                // SAFETY: the slot's own command buffer just began recording.
                unsafe { queries.begin(self.command) };
            }
        } else if let Some(queries) = &mut self.queries {
            queries.discard();
        }

        Ok(())
    }

    pub fn profile_gpu(&mut self, enabled: bool) {
        if enabled && !self.profile_gpu && self.queries.is_none() {
            self.queries = Queries::new(self.graphics.device.clone());
        }

        self.profile_gpu = enabled;
    }

    pub fn gpu_boundary(&mut self, stage: &'static str) {
        self.gpu_surface_boundary(stage, 0);
    }

    pub fn gpu_surface_boundary(&mut self, stage: &'static str, surface: u32) {
        if self.profile_gpu
            && self.recording
            && let Some(queries) = &mut self.queries
        {
            // SAFETY: the slot's recording command buffer, the one the queries began in.
            unsafe { queries.mark(self.command, stage, surface) };
        }
    }

    pub fn gpu_timings(&mut self, report: impl FnMut(GpuTiming)) {
        let Some(queries) = self
            .queries
            .as_mut()
            .filter(|queries| self.state != FenceState::Idle && queries.ready_to_read())
        else {
            return;
        };

        let dev = &self.graphics.device;

        if self.state == FenceState::Confirmed
            // SAFETY: the live fence belongs to the pending submission.
            || unsafe { (dev.functions().status)(dev.device(), self.fence) } == 0
        {
            queries.read(report);
        }
    }

    pub fn gpu_submit_timing(&self) -> Option<GpuSubmitTiming> {
        let timing = self.job_timing?;
        (self.queued() && timing.exported_ns != 0).then_some(timing)
    }

    pub fn profile_gpu_jobs(&mut self, enabled: bool) {
        self.job_timing = enabled.then(GpuSubmitTiming::default);
    }

    /// Capture the existing host queue timestamps for one download. Leave
    /// persistent job measurement and device timestamp queries unchanged.
    pub fn timed_download(&mut self) -> (Result<OwnedFd>, Option<GpuSubmitTiming>) {
        let temporary = self.job_timing.is_none();
        if temporary {
            self.profile_gpu_jobs(true);
        }
        let result = self.submit();
        let timing = if result.is_ok() {
            self.gpu_submit_timing()
        } else {
            None
        };
        if temporary {
            self.profile_gpu_jobs(false);
        }
        (result, timing)
    }

    /// Ends recording and submits. The returned sync_file signals on completion.
    pub fn submit(&mut self) -> Result<OwnedFd> {
        // SAFETY: no semaphores to wait for.
        unsafe { self.submit_waiting(&[], &[]) }
    }

    /// Like `submit`, but the commands wait for each of `waits` at the matching
    /// stage of `stages`.
    ///
    /// # Safety
    ///
    /// Each of `waits` must be a live binary semaphore of this device with a signal
    /// queued or done, and nothing else may wait on it.
    ///
    /// ```compile_fail,E0133
    /// fn probe(slot: &mut stilra_sys_vulkan_pipelines::submission::Submission) {
    ///     let _ = slot.submit_waiting(&[std::ptr::null_mut()], &[1]);
    /// }
    /// ```
    pub unsafe fn submit_waiting(&mut self, waits: &[Handle], stages: &[u32]) -> Result<OwnedFd> {
        assert_eq!(waits.len(), stages.len(), "one wait stage per semaphore");

        if !self.recording {
            return Err(Error::other("submit without a recording command buffer"));
        }

        self.gpu_boundary("gpu-output");
        let dev = &self.graphics.device;
        let mut info = SubmitInfo {
            wait_semaphore_count: waits.len() as u32,
            p_wait_semaphores: waits.as_ptr(),
            p_wait_dst_stage_mask: stages.as_ptr(),
            command_buffer_count: 1,
            p_command_buffers: &self.command,
            signal_semaphore_count: 1,
            p_signal_semaphores: &self.semaphore,
            ..Default::default()
        };

        let mut wait_info = self
            .probe_wait
            .as_ref()
            // SAFETY: upheld by the caller.
            .map(|probe| unsafe { probe.wait_info(waits, stages) });

        if let Some(wait_info) = &mut wait_info {
            wait_info.attach(&mut info);
        }

        let export = SemaphoreGetFdInfoKHR {
            semaphore: self.semaphore,
            handle_type: SEMAPHORE_HANDLE_SYNC_FD,
            ..Default::default()
        };

        let completion;

        if let Some(timing) = &mut self.timing {
            timing.submit_ns = stilra_sys::time::monotonic_ns();
        }

        // SAFETY: callers end active render passes before submit. Slot owns all sync objects.
        unsafe {
            self.recording = false;
            check((dev.functions().end)(self.command), "vkEndCommandBuffer")?;
            let queries = self.queries.as_mut().filter(|_| self.profile_gpu);
            let submit_ns = (queries.is_some() || self.job_timing.is_some())
                .then(stilra_sys::time::monotonic_ns);

            if let (Some(queries), Some(submit_ns)) = (queries, submit_ns) {
                queries.submitted_ns = submit_ns;
            }

            if let (Some(timing), Some(submit_ns)) = (&mut self.job_timing, submit_ns) {
                timing.submit_ns = submit_ns;
                timing.dependencies = info.wait_semaphore_count as usize;
            }

            let code = if self.graphics.instrumented {
                let started = stilra_sys::time::monotonic_ns();
                let code = (dev.functions().submit)(dev.queue(), 1, &info, self.fence);
                super::sim_counters::render_cpu(
                    stilra_sys::time::monotonic_ns().saturating_sub(started),
                );
                code
            } else {
                (dev.functions().submit)(dev.queue(), 1, &info, self.fence)
            };

            check(code, "vkQueueSubmit")?;

            if let Some(timing) = &mut self.job_timing {
                timing.queued_ns = stilra_sys::time::monotonic_ns();
            }

            self.state = FenceState::Submitted;
            self.replace_signal = true;
            if let Some(probe) = &self.probe_wait {
                probe.signal(self.job_timing.as_mut())?;
            }

            if let Some(timing) = &mut self.timing {
                timing.export_ns = stilra_sys::time::monotonic_ns();
            }

            if let Some(timing) = &mut self.job_timing {
                timing.export_ns = stilra_sys::time::monotonic_ns();
            }

            completion =
                export_sync_file(|fd| (dev.functions().export)(dev.device(), &export, fd))?;

            self.replace_signal = false;
            if let Some(timing) = &mut self.job_timing {
                timing.exported_ns = stilra_sys::time::monotonic_ns();
            }
        }

        match completion {
            Some(fd) => Ok(fd),
            // Private targets only need a readable descriptor for the compositor event loop.
            None if dev.modifier_fns().is_none() => {
                let signalled = || stilra_sys::eventfd::EventFd::new(1, false);
                Ok(stilra_sys::file_limit::with_spare(signalled)?.into_fd())
            }
            None => Err(Error::other(
                "graphics sync_file export returned no descriptor",
            )),
        }
    }
}
