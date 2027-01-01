//! A retry permission belongs only to content currently showing a placeholder.
use super::Pending;

pub(in crate::commit::dmabuf) use wm_commit_model::fallback::Fallback;

impl Pending {
    pub(in crate::commit::dmabuf) fn placeholder(&self) -> bool {
        !matches!(self.fallback, Fallback::None)
    }

    pub(in crate::commit::dmabuf) fn replace_placeholder(&mut self, placeholder: bool) -> bool {
        self.fallback.replace(placeholder)
    }

    pub(in crate::commit::dmabuf) fn request_recovery(&mut self) {
        if self.placeholder() && self.current.is_some() {
            self.fallback = Fallback::RetryPending;
        }
    }

    pub(in crate::commit::dmabuf) fn recovery_pending(&self) -> bool {
        matches!(self.fallback, Fallback::RetryPending)
    }

    /// Cancellation leaves missing content missing until a new import succeeds.
    pub(crate) fn cancel_recovery(&mut self) {
        if self.recovery_pending() {
            self.fallback = Fallback::Placeholder;
        }
    }
}
