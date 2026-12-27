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
    ) -> Result<()> {
        if !frame_follows && self.plan.deadline != 0 {
            self.plan.deadline = canvas
                .idle_upload_deadline(self.plan.deadline)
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

    pub fn expire(&mut self, canvas: &mut impl RenderCanvas) -> Result<()> {
        let Some(timer) = &mut self.timer else {
            return Ok(());
        };

        if !timer.expired()? {
            return Ok(());
        }

        if let Some(deadline) = self.plan.fired(monotonic_ns()) {
            return timer.set_at(deadline);
        }

        // The queue is busy, or a commit spare waits out its retention: come back then.
        if let Some(wait) = canvas.trim_idle_uploads(RETAIN_NS)? {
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
mod tests {
    use super::*;

    /// Timer arms for `frames` frames at 120 Hz; `follows(i)` says damage waits after frame i.
    fn timer_arms(frames: u64, follows: impl Fn(u64) -> bool) -> u64 {
        let mut plan = Plan::default();
        let mut arms = 0;

        for frame in 0..frames {
            plan.submitted(frame * 8_333_333);
            arms += u64::from(plan.completed(follows(frame)).is_some());
        }

        arms
    }

    #[test]
    fn flowing_frames_never_arm_the_timer() {
        assert_eq!(
            timer_arms(120, |frame| frame + 1 < 120),
            1,
            "only the last frame arms"
        );
        assert_eq!(timer_arms(119, |_| true), 0);
    }

    #[test]
    fn last_frame_arms_at_its_retention_deadline() {
        let mut plan = Plan::default();
        plan.submitted(1_000);

        assert_eq!(plan.completed(false), Some(1_000 + RETAIN_NS));
        assert_eq!(plan.completed(false), None, "already armed");
    }

    #[test]
    fn dropping_the_last_spare_disarms_its_wakeup() {
        let mut plan = Plan::default();
        plan.submitted(0);
        assert_eq!(plan.completed(false), Some(RETAIN_NS));

        plan.trimmed();
        assert_eq!(plan.completed(false), Some(0), "disarm the old timer");
        assert_eq!(plan.completed(false), None, "already disarmed");
    }

    #[test]
    fn short_lived_upload_preempts_a_spare_timer() {
        let spare = 30 * RETAIN_NS;
        let mut plan = Plan {
            deadline: spare,
            ..Plan::default()
        };
        assert_eq!(plan.completed(false), Some(spare));

        plan.submitted(RETAIN_NS);
        assert_eq!(plan.completed(false), Some(2 * RETAIN_NS));
        assert_eq!(plan.completed(false), None, "already rearmed");
    }

    #[test]
    fn short_lived_upload_preempts_spare_timer_after_backed_off_wake() {
        let mut plan = Plan::default();
        plan.submitted(0);
        assert_eq!(plan.completed(false), Some(RETAIN_NS));

        // Spare extends deadline to 3 s while the 100 ms timer is still armed.
        let spare = 30 * RETAIN_NS;
        plan.deadline = spare;
        assert_eq!(plan.fired(RETAIN_NS), Some(spare));
        assert_eq!(plan.deferrals, 0, "spare wake resets stream deferrals");

        // A later short-lived upload must still preempt the 3 s spare timer.
        plan.submitted(2 * RETAIN_NS);
        assert_eq!(plan.completed(false), Some(3 * RETAIN_NS));
    }

    #[test]
    fn a_frame_after_arming_moves_the_deadline_with_one_wake() {
        let mut plan = Plan::default();
        plan.submitted(0);
        plan.completed(false);
        plan.submitted(RETAIN_NS / 2);

        assert_eq!(plan.fired(RETAIN_NS), Some(RETAIN_NS + 2 * RETAIN_NS));
        assert_eq!(plan.fired(RETAIN_NS * 3), None, "due: trim");
        plan.trimmed();
        assert_eq!(plan.completed(false), None, "nothing left to trim");
    }

    #[test]
    fn active_stream_backs_off_wakes_and_true_idle_still_fires_at_retain_ns() {
        const FRAME_NS: u64 = 16_666_667;
        const FRAMES: u64 = 300; // 5 s at 60 fps

        let mut plan = Plan::default();
        let mut armed_deadline = 0u64;
        let mut wakes = 0u64;
        let mut arms = 0u64;

        for frame in 0..FRAMES {
            let now = frame * FRAME_NS;
            while armed_deadline != 0 && armed_deadline <= now {
                wakes += 1;
                armed_deadline = plan.fired(armed_deadline).unwrap_or(0);
            }

            plan.submitted(now);

            if let Some(deadline) = plan.completed(false) {
                armed_deadline = deadline;
                arms += 1;
            }
        }

        assert_eq!(arms, 1, "active stream should not re-arm per frame");
        assert!(
            wakes <= 8,
            "expected <= 8 backed-off wakes in 5s, got {wakes}"
        );
        assert!(
            armed_deadline > 0,
            "timer stays armed for eventual idle trim"
        );

        // Once frames stop, the armed timer trims and resets deferrals.
        assert_eq!(plan.fired(armed_deadline), None, "idle stream trims");
        plan.trimmed();

        // Next isolated frame arms at true-idle RETAIN_NS (100 ms) and trims on its first wake.
        let idle_frame = 6_000_000_000;
        plan.submitted(idle_frame);
        assert_eq!(plan.completed(false), Some(idle_frame + RETAIN_NS));
        assert_eq!(plan.fired(idle_frame + RETAIN_NS), None);
    }

    #[test]
    fn staging_idle_arms_and_reclaims_oversized_upload_staging() {
        use std::rc::Rc;
        use stilra_sys_vulkan::vk::{Area, Canvas, Device, QuadPipelines};

        let Ok(device) = Device::open(0) else {
            eprintln!("skipped: no Vulkan device");
            return;
        };
        let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
        let mut canvas = Canvas::new(graphics, 64, 64).unwrap();
        let mut uploads = canvas.uploads().unwrap();
        uploads.texture(1, 512, 512, true).unwrap();
        let pixels = vec![0xffu8; 512 * 512 * 4];
        uploads
            .write(
                1,
                Area {
                    x: 0,
                    y: 0,
                    width: 512,
                    height: 512,
                },
                &pixels,
                &[],
            )
            .unwrap();
        drop(uploads.paint().submit().unwrap());
        canvas.completed().unwrap();

        assert!(canvas.has_transient_uploads());
        assert!(canvas.memory().upload_ring > 512 * 1024);

        let poll = Poll::new().unwrap();
        let mut staging = StagingIdle::default();
        staging.submitted();
        staging.completed(&poll, false, &canvas).unwrap();
        assert!(staging.timer.is_some(), "STAGING_IDLE timer must be armed");

        assert_eq!(poll.wait().unwrap(), STAGING_IDLE);
        staging.expire(&mut canvas).unwrap();
        assert!(!canvas.has_transient_uploads());
        assert_eq!(canvas.memory().upload_ring, 512 * 1024);
    }

    #[test]
    fn staging_idle_arms_and_reclaims_idle_effect_images() {
        use std::rc::Rc;
        use stilra_sys_vulkan::vk::{Area, Canvas, Device, QuadPipelines};

        let Ok(device) = Device::open(0) else {
            eprintln!("skipped: no Vulkan device");
            return;
        };
        let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
        let mut canvas = Canvas::new(graphics, 64, 64).unwrap();
        let mut uploads = canvas.uploads().unwrap();
        let layer = uploads
            .layer(Area {
                x: 0,
                y: 0,
                width: 64,
                height: 64,
            })
            .unwrap()
            .finish();
        drop(layer);
        drop(uploads.paint().submit().unwrap());
        canvas.completed().unwrap();

        assert!(canvas.effect_bytes() > 0);
        assert!(canvas.has_transient_uploads());

        let poll = Poll::new().unwrap();
        let mut staging = StagingIdle::default();
        staging.submitted();
        staging.completed(&poll, false, &canvas).unwrap();
        assert!(staging.timer.is_some(), "STAGING_IDLE timer must be armed");

        assert_eq!(poll.wait().unwrap(), STAGING_IDLE);
        staging.expire(&mut canvas).unwrap();
        assert!(!canvas.has_transient_uploads());
        assert_eq!(canvas.effect_bytes(), 0);
    }
}
