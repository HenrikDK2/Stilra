//! A retry permission belongs only to content currently showing a placeholder.

#[derive(Default)]
pub enum Fallback {
    #[default]
    None,
    Placeholder,
    RetryPending,
}

impl Fallback {
    /// Returns the previous placeholder state for full-image damage and logging.
    /// A failed readback reasserts the placeholder without consuming its retry.
    pub fn replace(&mut self, placeholder: bool) -> bool {
        let previous = !matches!(self, Self::None);

        if !placeholder {
            *self = Self::None;
        } else if !previous {
            *self = Self::Placeholder;
        }

        previous
    }
}
