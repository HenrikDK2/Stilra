use super::constants::VK_NOT_READY;
use super::ffi::*;
use super::result::export_sync_file;
use super::{Device, SEMAPHORE_HANDLE_SYNC_FD, check};
use std::io::{Error, Result};
use std::os::fd::OwnedFd;
use std::ptr::{from_ref, null, null_mut};

/// `VK_COMMAND_BUFFER_USAGE_SIMULTANEOUS_USE_BIT`: the buffer may be pending several times.
const USAGE_SIMULTANEOUS_USE: u32 = 0x4;

/// Sync objects of one `Device::submit`: the exported semaphore and its completion fence.
pub struct Slot {
    pub(crate) semaphore: Handle,
    pub(crate) fence: Handle,
}

impl Device {
    /// Fetches the queue and creates its shared command pool.
    ///
    /// ```compile_fail,E0624
    /// fn probe(device: &mut stilra_sys_vulkan_device::Device) {
    ///     device.init_commands(u32::MAX).ok();
    /// }
    /// ```
    pub(crate) fn init_commands(&mut self, family: u32) -> Result<()> {
        let pool = CommandPoolCreateInfo {
            queue_family_index: family,
            ..Default::default()
        };

        // SAFETY: queue zero was requested in this family, and the device owns the pool.
        unsafe {
            (self.functions.queue)(self.device, family, 0, &mut self.queue);
            let mut handle = null_mut();
            check(
                (self.functions.pool)(self.device, &pool, null(), &mut handle),
                "vkCreateCommandPool",
            )?;
            self.pool = handle;
        }
        Ok(())
    }

    fn prepare_empty(&mut self) -> Result<()> {
        let mut buffer = null_mut();
        // SAFETY: the pool belongs to this device. Publish only a finished buffer.
        unsafe {
            let info = CommandBufferAllocateInfo {
                command_pool: self.pool,
                command_buffer_count: 1,
                ..Default::default()
            };

            check(
                (self.functions.allocate)(self.device, &info, &mut buffer),
                "vkAllocateCommandBuffers",
            )?;
            let begin = CommandBufferBeginInfo {
                flags: USAGE_SIMULTANEOUS_USE,
                ..Default::default()
            };

            check(
                (self.functions.begin)(buffer, &begin),
                "vkBeginCommandBuffer",
            )?;
            check((self.functions.end)(buffer), "vkEndCommandBuffer")?;
        }

        self.buffer = buffer;
        Ok(())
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

    /// Submit the recorded empty buffer. Watch a returned sync_file for EPOLLIN.
    /// `None` means the semaphore has already signaled.
    pub fn submit(&mut self) -> Result<Option<OwnedFd>> {
        if self.submission_failed {
            return Err(Error::other("reopen device after submission failure"));
        }

        if self.buffer.is_null() {
            self.prepare_empty()?;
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

        // SAFETY: unsignaled fence and binary semaphore, recorded simultaneous-use buffer.
        // The device retains all objects until fence completion, including on export error.
        let completion = unsafe {
            check(
                (self.functions.submit)(self.queue, 1, &info, slot.fence),
                "vkQueueSubmit",
            )?;
            export_sync_file(|fd| (self.functions.export)(self.device, &export, fd))?
        };

        self.submission_failed = false;
        Ok(completion)
    }
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn empty_submission_is_lazy_and_reuses_the_buffer() {
    let Ok(mut device) = Device::open(0) else {
        return eprintln!("skipped: no Vulkan device");
    };

    assert!(device.buffer.is_null());
    drop(device.submit().unwrap());
    let first = device.buffer;
    assert!(!first.is_null());
    drop(device.submit().unwrap());
    assert_eq!(device.buffer, first);
}
