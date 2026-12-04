use super::ffi::*;
use super::{Device, check};
use std::io::{Error, Result};
use std::os::fd::{FromRawFd, OwnedFd};
use std::ptr::{from_ref, null, null_mut};

pub(super) struct Slot {
    pub semaphore: Handle,
    pub fence: Handle,
}

impl Device {
    pub(super) fn init_commands(&mut self, family: u32) -> Result<()> {
        let pool = CommandPoolCreateInfo {
            queue_family_index: family,
            ..Default::default()
        };
        // SAFETY: queue zero was requested; record once, allow simultaneous pending submissions.
        unsafe {
            (self.f.queue)(self.device, family, 0, &mut self.queue);
            let mut handle = null_mut();
            check(
                (self.f.pool)(self.device, &pool, null(), &mut handle),
                "vkCreateCommandPool",
            )?;
            self.pool = handle;
            let info = CommandBufferAllocateInfo {
                command_pool: self.pool,
                command_buffer_count: 1,
                ..Default::default()
            };
            check(
                (self.f.allocate)(self.device, &info, &mut self.buffer),
                "vkAllocateCommandBuffers",
            )?;
            let begin = CommandBufferBeginInfo {
                flags: 4,
                ..Default::default()
            };
            check((self.f.begin)(self.buffer, &begin), "vkBeginCommandBuffer")?;
            check((self.f.end)(self.buffer), "vkEndCommandBuffer")
        }
    }

    fn acquire_slot(&mut self) -> Result<usize> {
        // SAFETY: mutable device access serializes use. Only reset a completed submission.
        unsafe {
            for (i, s) in self.slots.iter().enumerate() {
                let status = (self.f.status)(self.device, s.fence);
                if status == 1 {
                    continue;
                } // VK_NOT_READY
                check(status, "vkGetFenceStatus")?;
                check((self.f.reset)(self.device, 1, &s.fence), "vkResetFences")?;
                return Ok(i);
            }
            let export = ExportSemaphoreCreateInfo {
                handle_types: 16,
                ..Default::default()
            };
            let info = SemaphoreCreateInfo {
                p_next: from_ref(&export).cast(),
                ..Default::default()
            };
            let mut semaphore = null_mut();
            check(
                (self.f.semaphore)(self.device, &info, null(), &mut semaphore),
                "vkCreateSemaphore",
            )?;
            let info = FenceCreateInfo::default();
            let mut fence = null_mut();
            check(
                (self.f.fence)(self.device, &info, null(), &mut fence),
                "vkCreateFence",
            )
            .inspect_err(|_| (self.f.drop_semaphore)(self.device, semaphore, null()))?;
            self.slots.push(Slot { semaphore, fence });
            Ok(self.slots.len() - 1)
        }
    }

    /// Submit the recorded empty buffer. Watch the returned sync_file for EPOLLIN.
    pub fn submit(&mut self) -> Result<OwnedFd> {
        if self.submission_failed {
            return Err(Error::other("reopen device after submission failure"));
        }
        let index = self.acquire_slot()?;
        self.submission_failed = true;
        let s = &mut self.slots[index];
        let info = SubmitInfo {
            command_buffer_count: 1,
            p_command_buffers: &self.buffer,
            signal_semaphore_count: 1,
            p_signal_semaphores: &s.semaphore,
            ..Default::default()
        };
        let export = SemaphoreGetFdInfoKHR {
            semaphore: s.semaphore,
            handle_type: 16,
            ..Default::default()
        };
        let mut fd = -1;
        // SAFETY: unsignaled fence and binary semaphore, recorded simultaneous-use buffer.
        // The device retains all objects until fence completion, including on export error.
        unsafe {
            check(
                (self.f.submit)(self.queue, 1, &info, s.fence),
                "vkQueueSubmit",
            )?;
            check(
                (self.f.export)(self.device, &export, &mut fd),
                "vkGetSemaphoreFdKHR",
            )?;
        }
        self.submission_failed = false;
        if fd < 0 {
            return Err(Error::other("SYNC_FD export returned no descriptor"));
        }
        // SAFETY: successful SYNC_FD export transfers ownership of this new descriptor.
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }
}
