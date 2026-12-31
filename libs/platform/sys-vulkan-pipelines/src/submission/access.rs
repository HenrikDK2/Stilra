//! What callers may read of a submission slot, and the resources they may park in it.
use super::{Handle, PendingRead, ProbeWait, Submission};

impl Submission {
    /// The slot's command buffer, recording between `begin` and `submit`.
    #[inline]
    pub fn command(&self) -> Handle {
        self.command
    }

    /// # Safety
    ///
    /// `probe` must belong to this submission's device, and no submission may still
    /// wait on the one it replaces.
    pub unsafe fn set_probe_wait(&mut self, probe: ProbeWait) {
        self.probe_wait = Some(probe);
    }

    /// A download that has not been confirmed complete still holds its resources.
    #[inline]
    pub fn has_unfinished_read(&self) -> bool {
        self.unfinished_read.is_some()
    }

    /// # Safety
    ///
    /// No pending command may use what the previous holder kept alive.
    pub unsafe fn hold_unfinished_read(&mut self, held: Box<PendingRead>) {
        self.unfinished_read = Some(held);
    }

    /// Keeps `held` alive until the pending submission completes.
    pub fn retire(&self, held: Box<PendingRead>) {
        self.retired_outputs.borrow_mut().push(held);
    }
}
