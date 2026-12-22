//! A display whose flips land a settable time after the commit, driving `Timing` frame by frame.
use super::Timing;

/// A fixed refresh grid with its own idea of time, so that it can disagree with `Timing`.
pub(super) struct FakeDisplay {
    /// How long after its commit a flip lands, before it waits for the next vblank.
    pub delay: u64,
    period: u64,
    /// The panel takes a new frame this long before the timestamp of its flip: real ones do
    /// at the start of the blanking, whose end the kernel reports.
    blank: u64,
    vblank: u64,
}

impl FakeDisplay {
    pub fn new(timing: &Timing) -> Self {
        Self::blanking(timing, 0)
    }

    pub fn blanking(timing: &Timing, blank: u64) -> Self {
        Self {
            delay: 0,
            period: timing.period,
            blank,
            vblank: timing.period,
        }
    }

    /// One frame: repaint at the timing's deadline, or at once without one, `demand` ns of
    /// compose and GPU work, a commit that lands `delay` later on a vblank. Returns the
    /// landing timestamp.
    pub fn frame(&mut self, timing: &mut Timing, demand: u64) -> u64 {
        timing.observe(self.vblank, false);
        let deadline = timing.deadline(self.vblank);
        let start = deadline.unwrap_or(self.vblank);
        let ready = start + demand;

        if deadline.is_some() {
            timing.wake(start);
            timing.woke(start);
        }
        timing.compose_done(start + demand / 2);
        timing.gpu_done(ready);

        let mut landed = self.vblank + self.period;

        while landed - self.blank <= ready + self.delay {
            landed += self.period;
        }

        timing.flip_landed(landed);
        self.vblank = landed;

        landed
    }
}
