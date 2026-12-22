//! When to look at the connectors after hotplug events.
//!
//! A dock announces its monitors one after the other, and a monitor that wakes up can drop
//! and raise its line a few times. One look after the burst sees them all together.

#[cfg(test)]
mod tests;

/// The burst is over after this long without an event.
const QUIET_NS: u64 = 150_000_000;

/// Never wait longer than this after the first event.
const LIMIT_NS: u64 = 600_000_000;

#[derive(Default)]
pub struct Settle {
    /// Time of the first and of the last event not looked at yet.
    burst: Option<(u64, u64)>,
    /// A look is under way; events after its start need another one.
    looking: bool,
}

impl Settle {
    /// A hotplug event arrived.
    pub fn event(&mut self, now: u64) {
        let first = self.burst.map_or(now, |(first, _)| first);
        self.burst = Some((first, now));
    }

    /// The time to call [`Self::take`] at, if there is anything to wait for.
    pub fn due(&self) -> Option<u64> {
        let (first, last) = self.burst.filter(|_| !self.looking)?;

        Some(
            last.saturating_add(QUIET_NS)
                .min(first.saturating_add(LIMIT_NS)),
        )
    }

    /// Whether to look now. [`Self::looked`] must follow.
    pub fn take(&mut self, now: u64) -> bool {
        let due = self.due().is_some_and(|due| due <= now);

        if due {
            self.burst = None;
            self.looking = true;
        }

        due
    }

    pub fn looked(&mut self) {
        self.looking = false;
    }
}
