//! Observe fence completion before releasing submission and download resources.
use super::super::constants::VK_NOT_READY;
use super::{Result, Submission, check, leak, null};

/// `VK_TRUE` for `waitAll` in `vkWaitForFences`.
const WAIT_ALL: u32 = 1;

impl Submission {
    /// Completion was confirmed for this recording, not an earlier submission.
    /// `begin` clears the flag before any new commands may reference resources.
    pub(in crate::vk) fn confirmed(&self) -> bool {
        self.confirmed
    }

    /// Blocks until the pending submission, if any, completes.
    pub fn wait(&self) -> Result<()> {
        if self.pending && !self.confirmed {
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
        self.unfinished_read = None;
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
