//! A retry permission belongs only to content currently showing a placeholder.
use super::Pending;

#[derive(Default)]
pub(in crate::handlers::surface::linux_dmabuf) enum Fallback {
    #[default]
    None,
    Placeholder,
    RetryPending,
}

impl Fallback {
    /// Returns the previous placeholder state for full-image damage and logging.
    /// A failed readback reasserts the placeholder without consuming its retry.
    pub(in crate::handlers::surface::linux_dmabuf) fn replace(
        &mut self,
        placeholder: bool,
    ) -> bool {
        let previous = !matches!(self, Self::None);

        if !placeholder {
            *self = Self::None;
        } else if !previous {
            *self = Self::Placeholder;
        }

        previous
    }
}

impl Pending {
    pub(in crate::handlers::surface::linux_dmabuf) fn placeholder(&self) -> bool {
        !matches!(self.fallback, Fallback::None)
    }

    pub(in crate::handlers::surface::linux_dmabuf) fn replace_placeholder(
        &mut self,
        placeholder: bool,
    ) -> bool {
        self.fallback.replace(placeholder)
    }

    pub(in crate::handlers::surface::linux_dmabuf) fn request_recovery(&mut self) {
        if self.placeholder() && self.current.is_some() {
            self.fallback = Fallback::RetryPending;
        }
    }

    pub(in crate::handlers::surface::linux_dmabuf) fn recovery_pending(&self) -> bool {
        matches!(self.fallback, Fallback::RetryPending)
    }

    /// Cancellation leaves missing content missing until a new import succeeds.
    pub(crate) fn cancel_recovery(&mut self) {
        if self.recovery_pending() {
            self.fallback = Fallback::Placeholder;
        }
    }
}
