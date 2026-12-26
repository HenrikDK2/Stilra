//! Observe fence completion before releasing submission and download resources.
use super::super::constants::VK_NOT_READY;
use super::{FenceState, Result, Submission, check, leak, null};

/// `VK_TRUE` for `waitAll` in `vkWaitForFences`.
const WAIT_ALL: u32 = 1;

impl Submission {
    pub(in crate::vk) fn queued(&self) -> bool {
        self.state != FenceState::Idle
    }

    pub(super) fn replace_semaphore(&mut self) -> Result<()> {
        use super::{
            ExportSemaphoreCreateInfo, SEMAPHORE_HANDLE_SYNC_FD, SemaphoreCreateInfo, from_ref,
            null_mut,
        };
        let dev = &self.graphics.device;
        let export = ExportSemaphoreCreateInfo {
            handle_types: SEMAPHORE_HANDLE_SYNC_FD,
            ..Default::default()
        };
        let semaphore = SemaphoreCreateInfo {
            p_next: from_ref(&export).cast(),
            ..Default::default()
        };
        let mut signal = null_mut();
        // SAFETY: initial creation or the last submission has drained.
        unsafe {
            check(
                (dev.functions.semaphore)(dev.device, &semaphore, null(), &mut signal),
                "vkCreateSemaphore",
            )?;
            (dev.functions.drop_semaphore)(dev.device, self.semaphore, null());
        }

        self.semaphore = signal;
        self.replace_signal = false;
        Ok(())
    }

    /// Completion was confirmed for this recording, not an earlier submission.
    /// `begin` clears the flag before any new commands may reference resources.
    pub(in crate::vk) fn confirmed(&self) -> bool {
        self.state == FenceState::Confirmed
    }

    /// Blocks until the pending submission, if any, completes.
    pub fn wait(&self) -> Result<()> {
        if self.state == FenceState::Submitted {
            let dev = &self.graphics.device;

            #[cfg(test)]
            if self.fail_next_wait.replace(false) {
                return dev.check_fence(super::super::VK_TIMEOUT, "vkWaitForFences");
            }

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
        self.retired_outputs.get_mut().clear();
        self.unfinished_read = None;
        if self.queued() {
            self.state = FenceState::Confirmed;
        }

        Ok(())
    }

    pub fn ready(&self) -> Result<bool> {
        if self.state != FenceState::Submitted {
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
        if self.wait().is_err() && self.state == FenceState::Submitted {
            std::mem::forget(std::mem::take(self.retired_outputs.get_mut()));
            std::mem::forget(self.unfinished_read.take());
            std::mem::forget(self.queries.take());
            std::mem::forget(self.probe_wait.take());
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
