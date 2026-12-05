use std::time::Duration;

use stilra_wlclient::{Deadline, Error, Poll, monotonic_ns};

/// Visible indicator data with a one-shot timeout that restarts on every update.
///
/// ```no_run
/// use std::time::Duration;
/// use stilra_ui::widgets::TimedIndicator;
/// use stilra_wlclient::Poll;
///
/// # fn main() -> Result<(), stilra_wlclient::Error> {
/// let poll = Poll::new()?;
/// let mut indicator = TimedIndicator::new(Duration::from_millis(1500))?;
/// indicator.watch(&poll, 1)?;
/// indicator.show("Caps Lock on")?;
/// assert_eq!(indicator.visible(), Some(&"Caps Lock on"));
/// if poll.wait()? == 1 {
///     indicator.expire()?;
/// }
/// # Ok(())
/// # }
/// ```
pub struct TimedIndicator<T> {
    deadline: Deadline,
    duration_ns: u64,
    visible: Option<T>,
}

impl<T> TimedIndicator<T> {
    pub fn new(duration: Duration) -> Result<Self, Error> {
        Ok(Self {
            deadline: Deadline::new()?,
            duration_ns: u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX),
            visible: None,
        })
    }

    /// Register the token that the event loop passes to its expiry handler.
    pub fn watch(&self, poll: &Poll, token: u64) -> Result<(), Error> {
        self.deadline.watch(poll, token)
    }

    pub fn show(&mut self, value: T) -> Result<(), Error> {
        self.deadline
            .set(Some(monotonic_ns().saturating_add(self.duration_ns)))?;
        self.visible = Some(value);

        Ok(())
    }

    pub fn visible(&self) -> Option<&T> {
        self.visible.as_ref()
    }

    /// Clear the popup when the poll reports its expiry token.
    pub fn expire(&mut self) -> Result<(), Error> {
        self.deadline.fire()?;
        self.visible = None;

        Ok(())
    }
}
