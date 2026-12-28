use crate::COMPLETE;
use std::io::Result;
use stilra_sys::event::{Poll, Timer};
use stilra_sys::time::monotonic_ns;
use stilra_sys_vulkan_api::vk::RenderCanvas;

pub const STAGING_IDLE: u64 = COMPLETE + 3;
const RETAIN_NS: u64 = 100_000_000;
const MAX_BACKOFF_NS: u64 = 1_000_000_000;

/// When to arm the trim timer. Pure bookkeeping so the wake count is testable.
#[derive(Default)]
struct Plan {
    /// Last submit + `RETAIN_NS` or a spare's expiry. Zero disarms the timer.
    deadline: u64,
    /// Actual timer deadline. A spare can wait longer than a fresh upload.
    armed_at: u64,
    /// Consecutive timer wakes deferred while frames were still flowing.
    deferrals: u8,
}

impl Plan {
    fn submitted(&mut self, now: u64) {
        self.deadline = now + RETAIN_NS;
    }

    /// A frame completed. Arms only when no frame follows: while frames flow the deadline just
    /// moves, so the timer never wakes the loop.
    fn completed(&mut self, frame_follows: bool) -> Option<u64> {
        if frame_follows || self.deadline == self.armed_at {
            return None;
        }

        if self.deadline == 0 {
            self.armed_at = 0;
            self.deferrals = 0;
            return Some(0);
        }

        // Let an earlier wake check a moved deadline, and keep active-stream backoff armed,
        // instead of setting the timer per frame.
        if self.armed_at != 0 && (self.armed_at < self.deadline || self.deferrals > 0) {
            return None;
        }

        self.armed_at = self.deadline;

        Some(self.deadline)
    }

    /// The timer fired: back off for a moved deadline during active streams, else trim.
    fn fired(&mut self, now: u64) -> Option<u64> {
        if now < self.deadline {
            let next_deferrals = self.deferrals.saturating_add(1);
            let backoff = (RETAIN_NS << next_deferrals.min(4)).min(MAX_BACKOFF_NS);
            let backed_off = now.saturating_add(backoff);

            let next = if self.deadline > backed_off {
                self.deferrals = 0;
                self.deadline
            } else {
                self.deferrals = next_deferrals;
                backed_off
            };

            self.armed_at = next;
            return Some(next);
        }

        self.armed_at = 0;
        self.deferrals = 0;

        None
    }

    fn trimmed(&mut self) {
        self.deadline = 0;
        self.deferrals = 0;
    }
}

/// Keep large staging allocations through a burst without waking the loop per frame.
#[derive(Default)]
pub struct StagingIdle {
    timer: Option<Timer>,
    plan: Plan,
}

impl StagingIdle {
    pub fn submitted(&mut self) {
        self.plan.submitted(monotonic_ns());
    }

    pub fn completed(
        &mut self,
        poll: &Poll,
        frame_follows: bool,
        canvas: &impl RenderCanvas,
        extra_deadline: Option<u64>,
    ) -> Result<()> {
        if !frame_follows {
            let canvas_deadline = (self.plan.deadline != 0)
                .then(|| canvas.idle_upload_deadline(self.plan.deadline))
                .flatten();
            self.plan.deadline = match (canvas_deadline, extra_deadline) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            }
            .unwrap_or_default();
        }

        let Some(deadline) = self.plan.completed(frame_follows) else {
            return Ok(());
        };

        let timer = match &self.timer {
            Some(timer) => timer,
            None => {
                // PERF: Cap glibc malloc arenas once early when GPU staging is initialized
                // so worker threads do not hold excess idle arena slack.
                static ARENA_LIMIT: std::sync::Once = std::sync::Once::new();
                ARENA_LIMIT.call_once(|| {
                    let _ = stilra_sys::memory::limit_malloc_arenas(2);
                });
                self.timer.insert(Timer::registered(poll, STAGING_IDLE)?)
            }
        };

        timer.set_at(deadline)
    }

    pub fn expire(
        &mut self,
        canvas: &mut impl RenderCanvas,
        extra_trim: impl FnOnce() -> Option<u64>,
    ) -> Result<()> {
        let Some(timer) = &mut self.timer else {
            return Ok(());
        };

        if !timer.expired()? {
            return Ok(());
        }

        if let Some(deadline) = self.plan.fired(monotonic_ns()) {
            return timer.set_at(deadline);
        }

        // The queue is busy, or a commit spare / idle import waits out its retention.
        let canvas_wait = canvas.trim_idle_uploads(RETAIN_NS)?;
        let extra_wait = extra_trim();
        if let Some(wait) = match (canvas_wait, extra_wait) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        } {
            let deadline = monotonic_ns() + wait.max(1);
            self.plan.armed_at = deadline;

            return timer.set_at(deadline);
        }

        self.plan.trimmed();
        // PERF: Reclaim idle glibc heap slack once on transition to idle after
        // GPU upload staging is trimmed (never on hot frame paths).
        stilra_sys::memory::release_unused_heap();

        Ok(())
    }
}

#[cfg(test)]
mod tests;
