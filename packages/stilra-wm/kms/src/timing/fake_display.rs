//! A display whose flips land a settable time after the commit, driving `Timing` frame by frame.
use super::Timing;

/// Flip delay of a fake display on the refresh grid of its `Timing`; it can change between frames.
pub(super) struct FakeDisplay {
    /// How long after its commit a flip lands, before it waits for the next vblank.
    pub delay: u64,
    vblank: u64,
}

impl FakeDisplay {
    pub fn new(timing: &Timing) -> Self {
        Self {
            delay: 0,
            vblank: timing.period,
        }
    }

    /// One frame: repaint at the timing's deadline, `demand` ns of compose and GPU work,
    /// a commit that lands `delay` later on a vblank. Returns the landing timestamp.
    pub fn frame(&mut self, timing: &mut Timing, demand: u64) -> u64 {
        timing.observe(self.vblank, false);
        let deadline = timing.deadline(self.vblank).unwrap();
        let ready = deadline + demand;

        timing.wake(deadline);
        timing.woke(deadline);
        timing.compose_done(deadline + demand / 2);
        timing.gpu_done(ready);

        let landed = timing.next_vblank(ready + self.delay);

        timing.flip_landed(landed);
        self.vblank = landed;

        landed
    }
}
