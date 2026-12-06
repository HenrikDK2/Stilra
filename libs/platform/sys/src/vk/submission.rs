use super::ffi::*;
use super::{QuadPipelines, SEMAPHORE_HANDLE_SYNC_FD, check};
use std::io::{Error, Result};
use std::os::fd::{FromRawFd, OwnedFd};
use std::ptr::{from_ref, null, null_mut};
use std::rc::Rc;

/// `VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT`.
const USAGE_ONE_TIME_SUBMIT: u32 = 0x1;

/// `VK_TRUE` for `waitAll` in `vkWaitForFences`.
const WAIT_ALL: u32 = 1;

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
                check(
                    (dev.functions.status)(dev.device, self.fence),
                    "graphics fence pending",
                )?;
                check(
                    (dev.functions.reset)(dev.device, 1, &self.fence),
                    "vkResetFences",
                )?;
                self.pending = false;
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
            )
        }
    }

    /// Ends recording and submits. The returned sync_file signals on completion.
    pub fn submit(&mut self) -> Result<OwnedFd> {
        self.submit_waiting(&[], &[])
    }

    /// Like `submit`, but the commands wait for each of `waits` at the matching
    /// stage of `stages`.
    pub fn submit_waiting(&mut self, waits: &[Handle], stages: &[u32]) -> Result<OwnedFd> {
        assert_eq!(waits.len(), stages.len(), "one wait stage per semaphore");

        let dev = &self.graphics.device;
        let info = SubmitInfo {
            wait_semaphore_count: waits.len() as u32,
            p_wait_semaphores: waits.as_ptr(),
            p_wait_dst_stage_mask: stages.as_ptr(),
            command_buffer_count: 1,
            p_command_buffers: &self.command,
            signal_semaphore_count: 1,
            p_signal_semaphores: &self.semaphore,
            ..Default::default()
        };

        let export = SemaphoreGetFdInfoKHR {
            semaphore: self.semaphore,
            handle_type: SEMAPHORE_HANDLE_SYNC_FD,
            ..Default::default()
        };

        let mut fd = -1;

        // SAFETY: callers end active render passes before submit. Slot owns all sync objects.
        unsafe {
            check((dev.functions.end)(self.command), "vkEndCommandBuffer")?;
            check(
                (dev.functions.submit)(dev.queue, 1, &info, self.fence),
                "vkQueueSubmit",
            )?;
            self.pending = true;
            check(
                (dev.functions.export)(dev.device, &export, &mut fd),
                "vkGetSemaphoreFdKHR",
            )?;
        }

        // A SYNC_FD export can return -1 for already completed work. Private
        // targets only need a readable descriptor for the compositor event loop.
        if fd == -1 && dev.modifier_fns.is_none() {
            return Ok(crate::eventfd::EventFd::new(1, false)?.into_fd());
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
        if self.pending {
            let dev = &self.graphics.device;

            // SAFETY: wait only for a fence attached to a successful submission.
            unsafe {
                check(
                    (self.graphics.functions.wait)(dev.device, 1, &self.fence, WAIT_ALL, u64::MAX),
                    "vkWaitForFences",
                )?
            };
        }

        Ok(())
    }
}

impl Drop for Submission {
    fn drop(&mut self) {
        let _ = self.wait();
        let dev = &self.graphics.device;

        // SAFETY: slot has drained or device was lost. Pool owns its command buffer.
        unsafe {
            (dev.functions.drop_semaphore)(dev.device, self.semaphore, null());
            (dev.functions.drop_fence)(dev.device, self.fence, null());
            (dev.functions.drop_pool)(dev.device, self.pool, null());
        }
    }
}
