use super::ffi::*;
use super::profile_wait::ProbeWait;
use super::timestamps::{GpuSubmitTiming, GpuTiming, Queries, SubmitDiagnostics};
use super::{QuadPipelines, SEMAPHORE_HANDLE_SYNC_FD, check, leak};
use std::io::{Error, Result};
use std::os::fd::{FromRawFd, OwnedFd};
use std::ptr::{from_ref, null, null_mut};
use std::rc::Rc;

/// `VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT`.
const USAGE_ONE_TIME_SUBMIT: u32 = 0x1;

/// `VK_TRUE` for `waitAll` in `vkWaitForFences`.
const WAIT_ALL: u32 = 1;
const VK_NOT_READY: i32 = 1;

/// Reuses one command buffer once the event loop consumes its sync_file.
pub(super) struct Submission {
    graphics: Rc<QuadPipelines>,
    /// Pool owning only `command`; reset as a whole before each recording.
    pool: Handle,
    pub command: Handle,
    /// Signals when the last submission completes.
    fence: Handle,
    /// Signaled by each submission and exported as its sync_file.
    semaphore: Handle,
    /// `fence` belongs to a submission that has not been waited for or reset.
    pending: bool,
    /// The event loop has checked completion after the exported fence signaled.
    confirmed: bool,
    pub(super) timing: Option<SubmitDiagnostics>,
    queries: Option<Queries>,
    profile_gpu: bool,
    job_timing: Option<GpuSubmitTiming>,
    pub(super) probe_wait: Option<ProbeWait>,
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
            pending: false,
            confirmed: false,
            timing: None,
            queries: None,
            profile_gpu: false,
            job_timing: None,
            probe_wait: None,
        };

        slot.allocate()?;

        Ok(slot)
    }

    /// Creates the pool, command buffer, fence and exportable semaphore.
    /// Handles stay null after a failure so `Drop` releases only what exists.
    fn allocate(&mut self) -> Result<()> {
        let dev = &self.graphics.device;
        let pool = CommandPoolCreateInfo {
            queue_family_index: dev.family,
            ..Default::default()
        };

        let export = ExportSemaphoreCreateInfo {
            handle_types: SEMAPHORE_HANDLE_SYNC_FD,
            ..Default::default()
        };

        let semaphore = SemaphoreCreateInfo {
            p_next: from_ref(&export).cast(),
            ..Default::default()
        };

        // SAFETY: all children belong to this graphics queue family and are retained by the slot.
        unsafe {
            check(
                (dev.functions.pool)(dev.device, &pool, null(), &mut self.pool),
                "vkCreateCommandPool",
            )?;
            let buffer = CommandBufferAllocateInfo {
                command_pool: self.pool,
                command_buffer_count: 1,
                ..Default::default()
            };

            check(
                (dev.functions.allocate)(dev.device, &buffer, &mut self.command),
                "vkAllocateCommandBuffers",
            )?;
            check(
                (dev.functions.fence)(
                    dev.device,
                    &FenceCreateInfo::default(),
                    null(),
                    &mut self.fence,
                ),
                "vkCreateFence",
            )?;
            check(
                (dev.functions.semaphore)(dev.device, &semaphore, null(), &mut self.semaphore),
                "vkCreateSemaphore",
            )?;
        }

        Ok(())
    }

    /// Starts recording. Fails while the previous submission is still running.
    pub fn begin(&mut self) -> Result<()> {
        let dev = &self.graphics.device;

        // SAFETY: reset pool and fence only after the previous submission completes.
        unsafe {
            if self.pending {
                if !self.confirmed {
                    let check_started = self
                        .timing
                        .as_ref()
                        .map(|_| stilra_sys::time::monotonic_ns());
                    let status = (dev.functions.status)(dev.device, self.fence);

                    if let (Some(timing), Some(started)) = (&mut self.timing, check_started) {
                        timing.fence_check_ns = stilra_sys::time::monotonic_ns() - started;
                    }

                    check(status, "graphics fence pending")?;
                }

                check(
                    (dev.functions.reset)(dev.device, 1, &self.fence),
                    "vkResetFences",
                )?;
                self.pending = false;
                self.confirmed = false;
            }

            check(
                (self.graphics.functions.reset_pool)(dev.device, self.pool, 0),
                "vkResetCommandPool",
            )?;
            let begin = CommandBufferBeginInfo {
                flags: USAGE_ONE_TIME_SUBMIT,
                ..Default::default()
            };

            check(
                (dev.functions.begin)(self.command, &begin),
                "vkBeginCommandBuffer",
            )?;
        }

        self.probe_wait = None;

        if self.profile_gpu {
            if let Some(queries) = &mut self.queries {
                queries.begin(self.command);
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
            && let Some(queries) = &mut self.queries
        {
            queries.mark(self.command, stage, surface);
        }
    }

    pub fn gpu_timings(&mut self, report: impl FnMut(GpuTiming)) {
        let Some(queries) = self
            .queries
            .as_mut()
            .filter(|queries| self.pending && queries.ready_to_read())
        else {
            return;
        };

        let dev = &self.graphics.device;

        // SAFETY: the live fence belongs to the pending submission.
        if self.confirmed || unsafe { (dev.functions.status)(dev.device, self.fence) } == 0 {
            queries.read(report);
        }
    }

    pub fn gpu_submit_timing(&self) -> Option<GpuSubmitTiming> {
        let timing = self.job_timing?;
        (self.pending && timing.exported_ns != 0).then_some(timing)
    }

    pub fn profile_gpu_jobs(&mut self, enabled: bool) {
        self.job_timing = enabled.then(GpuSubmitTiming::default);
    }

    /// Ends recording and submits. The returned sync_file signals on completion.
    pub fn submit(&mut self) -> Result<OwnedFd> {
        self.submit_waiting(&[], &[])
    }

    /// Like `submit`, but the commands wait for each of `waits` at the matching
    /// stage of `stages`.
    pub fn submit_waiting(&mut self, waits: &[Handle], stages: &[u32]) -> Result<OwnedFd> {
        assert_eq!(waits.len(), stages.len(), "one wait stage per semaphore");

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
            .map(|probe| probe.wait_info(waits, stages));

        if let Some(wait_info) = &mut wait_info {
            wait_info.attach(&mut info);
        }

        let export = SemaphoreGetFdInfoKHR {
            semaphore: self.semaphore,
            handle_type: SEMAPHORE_HANDLE_SYNC_FD,
            ..Default::default()
        };

        let mut fd = -1;

        if let Some(timing) = &mut self.timing {
            timing.submit_ns = stilra_sys::time::monotonic_ns();
        }

        // SAFETY: callers end active render passes before submit. Slot owns all sync objects.
        unsafe {
            check((dev.functions.end)(self.command), "vkEndCommandBuffer")?;
            let queries = self.queries.as_mut().filter(|_| self.profile_gpu);
            let submit_ns = (queries.is_some() || self.job_timing.is_some())
                .then(stilra_sys::time::monotonic_ns);

            if let Some(queries) = queries {
                queries.submitted_ns = submit_ns.unwrap();
            }

            if let Some(timing) = &mut self.job_timing {
                timing.submit_ns = submit_ns.unwrap();
                timing.dependencies = info.wait_semaphore_count as usize;
            }

            check(
                (dev.functions.submit)(dev.queue, 1, &info, self.fence),
                "vkQueueSubmit",
            )?;

            if let Some(timing) = &mut self.job_timing {
                timing.queued_ns = stilra_sys::time::monotonic_ns();
            }

            self.pending = true;

            if let Some(probe) = &self.probe_wait {
                probe.signal(self.job_timing.as_mut())?;
            }

            if let Some(timing) = &mut self.timing {
                timing.export_ns = stilra_sys::time::monotonic_ns();
            }

            if let Some(timing) = &mut self.job_timing {
                timing.export_ns = stilra_sys::time::monotonic_ns();
            }

            check(
                (dev.functions.export)(dev.device, &export, &mut fd),
                "vkGetSemaphoreFdKHR",
            )?;

            if let Some(timing) = &mut self.job_timing {
                timing.exported_ns = stilra_sys::time::monotonic_ns();
            }
        }

        // A SYNC_FD export can return -1 for already completed work. Private
        // targets only need a readable descriptor for the compositor event loop.
        if fd == -1 && dev.modifier_fns.is_none() {
            return Ok(stilra_sys::eventfd::EventFd::new(1, false)?.into_fd());
        }

        if fd < 0 {
            return Err(Error::other(
                "graphics sync_file export returned no descriptor",
            ));
        }

        // SAFETY: successful export transferred this descriptor to the caller.
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }

    /// Blocks until the pending submission, if any, completes.
    pub fn wait(&self) -> Result<()> {
        if self.pending && !self.confirmed {
            let dev = &self.graphics.device;

            // SAFETY: wait only for a fence attached to a successful submission.
            unsafe {
                dev.check_fence(
                    (self.graphics.functions.wait)(
                        dev.device,
                        1,
                        &self.fence,
                        WAIT_ALL,
                        dev.fence_timeout(),
                    ),
                    "vkWaitForFences",
                )?
            };
        }

        Ok(())
    }

    pub fn confirm_completion(&mut self) -> Result<()> {
        self.wait()?;
        self.confirmed = self.pending;

        Ok(())
    }

    pub fn ready(&self) -> Result<bool> {
        if !self.pending || self.confirmed {
            return Ok(true);
        }

        let dev = &self.graphics.device;
        // SAFETY: the live fence belongs to the pending submission.
        let status = unsafe { (dev.functions.status)(dev.device, self.fence) };

        if status == VK_NOT_READY {
            return Ok(false);
        }

        check(status, "vkGetFenceStatus")?;

        Ok(true)
    }
}

impl Drop for Submission {
    fn drop(&mut self) {
        // A fence that never signals leaks the slot: destroying it in flight is worse.
        if self.wait().is_err() && self.pending && !self.confirmed {
            leak(&self.graphics);
            return;
        }

        let dev = &self.graphics.device;

        // SAFETY: slot has drained or device was lost. Pool owns its command buffer.
        unsafe {
            (dev.functions.drop_semaphore)(dev.device, self.semaphore, null());
            (dev.functions.drop_fence)(dev.device, self.fence, null());
            (dev.functions.drop_pool)(dev.device, self.pool, null());
        }
    }
}
