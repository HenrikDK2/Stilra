use super::ffi::*;
use super::{Device, SEMAPHORE_HANDLE_SYNC_FD, check};
use std::io::{Error, Result};
use std::os::fd::{FromRawFd, OwnedFd};
use std::ptr::{from_ref, null, null_mut};

/// `VK_NOT_READY`: the fence has not signaled yet.
const VK_NOT_READY: i32 = 1;

/// `VK_COMMAND_BUFFER_USAGE_SIMULTANEOUS_USE_BIT`: the buffer may be pending several times.
const USAGE_SIMULTANEOUS_USE: u32 = 0x4;

/// Sync objects of one `Device::submit`: the exported semaphore and its completion fence.
pub(super) struct Slot {
    pub semaphore: Handle,
    pub fence: Handle,
}

impl Device {
    /// Fetches the queue and records the empty command buffer `submit` reuses.
    pub(super) fn init_commands(&mut self, family: u32) -> Result<()> {
        let pool = CommandPoolCreateInfo {
            queue_family_index: family,
            ..Default::default()
        };

        // SAFETY: queue zero was requested; record once, allow simultaneous pending submissions.
        unsafe {
            (self.functions.queue)(self.device, family, 0, &mut self.queue);
            let mut handle = null_mut();
            check(
                (self.functions.pool)(self.device, &pool, null(), &mut handle),
                "vkCreateCommandPool",
            )?;
            self.pool = handle;
            let info = CommandBufferAllocateInfo {
                command_pool: self.pool,
                command_buffer_count: 1,
                ..Default::default()
            };

            check(
                (self.functions.allocate)(self.device, &info, &mut self.buffer),
                "vkAllocateCommandBuffers",
            )?;
            let begin = CommandBufferBeginInfo {
                flags: USAGE_SIMULTANEOUS_USE,
                ..Default::default()
            };

            check(
                (self.functions.begin)(self.buffer, &begin),
                "vkBeginCommandBuffer",
            )?;
            check((self.functions.end)(self.buffer), "vkEndCommandBuffer")
        }
    }

    /// Index of a slot whose fence signaled, reset for reuse, or of a newly created slot.
    fn acquire_slot(&mut self) -> Result<usize> {
        // SAFETY: mutable device access serializes use. Only reset a completed submission.
        unsafe {
            for (index, slot) in self.slots.iter().enumerate() {
                let status = (self.functions.status)(self.device, slot.fence);

                if status == VK_NOT_READY {
                    continue;
                }

                check(status, "vkGetFenceStatus")?;
                check(
                    (self.functions.reset)(self.device, 1, &slot.fence),
                    "vkResetFences",
                )?;
                return Ok(index);
            }

            let export = ExportSemaphoreCreateInfo {
                handle_types: SEMAPHORE_HANDLE_SYNC_FD,
                ..Default::default()
            };

            let info = SemaphoreCreateInfo {
                p_next: from_ref(&export).cast(),
                ..Default::default()
            };

            let mut semaphore = null_mut();
            check(
                (self.functions.semaphore)(self.device, &info, null(), &mut semaphore),
                "vkCreateSemaphore",
            )?;

            let info = FenceCreateInfo::default();
            let mut fence = null_mut();
            check(
                (self.functions.fence)(self.device, &info, null(), &mut fence),
                "vkCreateFence",
            )
            .inspect_err(|_| (self.functions.drop_semaphore)(self.device, semaphore, null()))?;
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
        let slot = &mut self.slots[index];
        let info = SubmitInfo {
            command_buffer_count: 1,
            p_command_buffers: &self.buffer,
            signal_semaphore_count: 1,
            p_signal_semaphores: &slot.semaphore,
            ..Default::default()
        };

        let export = SemaphoreGetFdInfoKHR {
            semaphore: slot.semaphore,
            handle_type: SEMAPHORE_HANDLE_SYNC_FD,
            ..Default::default()
        };

        let mut fd = -1;

        // SAFETY: unsignaled fence and binary semaphore, recorded simultaneous-use buffer.
        // The device retains all objects until fence completion, including on export error.
        unsafe {
            check(
                (self.functions.submit)(self.queue, 1, &info, slot.fence),
                "vkQueueSubmit",
            )?;
            check(
                (self.functions.export)(self.device, &export, &mut fd),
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
