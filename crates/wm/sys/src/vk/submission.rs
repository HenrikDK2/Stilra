use super::ffi::*;
use super::{QuadPipelines, check};
use std::io::{Error, Result};
use std::os::fd::{FromRawFd, OwnedFd};
use std::ptr::{from_ref, null, null_mut};
use std::rc::Rc;

/// Reuses one command buffer once the event loop consumes its sync_file.
pub(super) struct Submission {
    graphics: Rc<QuadPipelines>,
    pool: Handle,
    pub command: Handle,
    fence: Handle,
    semaphore: Handle,
    pending: bool,
}

impl Submission {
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

    fn allocate(&mut self) -> Result<()> {
        let dev = &self.graphics.device;
        let pool = CommandPoolCreateInfo {
            queue_family_index: dev.family,
            ..Default::default()
        };
        let export = ExportSemaphoreCreateInfo {
            handle_types: 16,
            ..Default::default()
        };
        let semaphore = SemaphoreCreateInfo {
            p_next: from_ref(&export).cast(),
            ..Default::default()
        };
        // SAFETY: all children belong to this graphics queue family and are retained by the slot.
        unsafe {
            check(
                (dev.f.pool)(dev.device, &pool, null(), &mut self.pool),
                "vkCreateCommandPool",
            )?;
            let buffer = CommandBufferAllocateInfo {
                command_pool: self.pool,
                command_buffer_count: 1,
                ..Default::default()
            };
            check(
                (dev.f.allocate)(dev.device, &buffer, &mut self.command),
                "vkAllocateCommandBuffers",
            )?;
            check(
                (dev.f.fence)(
                    dev.device,
                    &FenceCreateInfo::default(),
                    null(),
                    &mut self.fence,
                ),
                "vkCreateFence",
            )?;
            check(
                (dev.f.semaphore)(dev.device, &semaphore, null(), &mut self.semaphore),
                "vkCreateSemaphore",
            )?;
        }
        Ok(())
    }

    pub fn begin(&mut self) -> Result<()> {
        let dev = &self.graphics.device;
        // SAFETY: reset pool and fence only after the previous submission completes.
        unsafe {
            if self.pending {
                check(
                    (dev.f.status)(dev.device, self.fence),
                    "graphics fence pending",
                )?;
                check((dev.f.reset)(dev.device, 1, &self.fence), "vkResetFences")?;
                self.pending = false;
            }
            check(
                (self.graphics.functions.reset_pool)(dev.device, self.pool, 0),
                "vkResetCommandPool",
            )?;
            let begin = CommandBufferBeginInfo {
                flags: 1,
                ..Default::default()
            };
            check((dev.f.begin)(self.command, &begin), "vkBeginCommandBuffer")
        }
    }

    pub fn submit(&mut self) -> Result<OwnedFd> {
        let dev = &self.graphics.device;
        let info = SubmitInfo {
            command_buffer_count: 1,
            p_command_buffers: &self.command,
            signal_semaphore_count: 1,
            p_signal_semaphores: &self.semaphore,
            ..Default::default()
        };
        let export = SemaphoreGetFdInfoKHR {
            semaphore: self.semaphore,
            handle_type: 16,
            ..Default::default()
        };
        let mut fd = -1;
        // SAFETY: callers end active render passes before submit. Slot owns all sync objects.
        unsafe {
            check((dev.f.end)(self.command), "vkEndCommandBuffer")?;
            check(
                (dev.f.submit)(dev.queue, 1, &info, self.fence),
                "vkQueueSubmit",
            )?;
            self.pending = true;
            check(
                (dev.f.export)(dev.device, &export, &mut fd),
                "vkGetSemaphoreFdKHR",
            )?;
        }
        if fd < 0 {
            return Err(Error::other(
                "graphics sync_file export returned no descriptor",
            ));
        }
        // SAFETY: successful export transferred this descriptor to the caller.
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }

    pub fn wait(&self) -> Result<()> {
        if self.pending {
            let dev = &self.graphics.device;
            // SAFETY: wait only for a fence attached to a successful submission.
            unsafe {
                check(
                    (self.graphics.functions.wait)(dev.device, 1, &self.fence, 1, u64::MAX),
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
            (dev.f.drop_semaphore)(dev.device, self.semaphore, null());
            (dev.f.drop_fence)(dev.device, self.fence, null());
            (dev.f.drop_pool)(dev.device, self.pool, null());
        }
    }
}
