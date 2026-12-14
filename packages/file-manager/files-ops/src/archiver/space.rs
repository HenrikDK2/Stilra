//! Invocation-local extraction space accounting, polled by the child runner.

use std::{
    io,
    path::Path,
    time::{Duration, Instant},
};

use stilra_sys::fs::statvfs;

use super::LISTING_SLACK;

/// Free space left untouched when the extraction size is unknown.
const FREE_SPACE_RESERVE: u64 = 1 << 30;
const CHECK_INTERVAL: Duration = Duration::from_millis(25);

pub(super) struct Written<'a> {
    staging: &'a Path,
    budget: Option<Budget>,
    next: Instant,
}

impl<'a> Written<'a> {
    pub fn new(staging: &'a Path, limit: Option<u64>) -> Self {
        Self {
            staging,
            budget: statvfs(staging)
                .ok()
                .map(|space| Budget::new(space.available, limit)),
            next: Instant::now() + CHECK_INTERVAL,
        }
    }

    pub fn check(&mut self) -> io::Result<()> {
        let now = Instant::now();

        if now >= self.next {
            self.next = now + CHECK_INTERVAL;
            return self.finish();
        }

        self.budget.as_ref().map_or(Ok(()), Budget::check)
    }

    /// Sample without throttling, including writes inside the last polling interval.
    pub fn finish(&mut self) -> io::Result<()> {
        let Some(budget) = self.budget.as_mut() else {
            return Ok(());
        };

        if let Ok(space) = statvfs(self.staging) {
            budget.observe(space.available);
        }

        budget.check()
    }
}

struct Budget {
    start: u64,
    allowed: u64,
    exceeded: bool,
}

impl Budget {
    fn new(start: u64, limit: Option<u64>) -> Self {
        Self {
            start,
            allowed: limit
                .unwrap_or_else(|| start.saturating_sub(FREE_SPACE_RESERVE).max(LISTING_SLACK)),
            exceeded: false,
        }
    }

    fn observe(&mut self, available: u64) {
        self.exceeded |= self.start.saturating_sub(available) > self.allowed;
    }

    fn check(&self) -> io::Result<()> {
        if self.exceeded {
            Err(io::Error::other("The archive expands past the free space"))
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests;
