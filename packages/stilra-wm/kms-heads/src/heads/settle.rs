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
}

impl Settle {
    /// A hotplug event arrived.
    pub fn event(&mut self, now: u64) {
        let first = self.burst.map_or(now, |(first, _)| first);
        self.burst = Some((first, now));
    }

    /// The time to call [`Self::take`] at, if there is anything to look at.
    pub fn due(&self) -> Option<u64> {
        let (first, last) = self.burst?;

        Some(
            last.saturating_add(QUIET_NS)
                .min(first.saturating_add(LIMIT_NS)),
        )
    }

    /// Whether to look now, which takes everything up to now into account. An event that
    /// arrives during the look needs another one.
    pub fn take(&mut self, now: u64) -> bool {
        let due = self.due().is_some_and(|due| due <= now);

        if due {
            self.burst = None;
        }

        due
    }
}
