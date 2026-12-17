//! When the dumb buffers stand idle behind GPU scanout and may be freed.

/// Consecutive GPU page flips that landed with nothing else on screen or queued.
#[derive(Default)]
pub(in crate::backend::kms) struct GpuStreak(u8);

/// GPU flips that must land before the dumb buffers are off screen: the one that just
/// landed and the one it replaced.
const FLIPS: u8 = 2;

impl GpuStreak {
    /// A page flip landed. `idle` is true for a GPU frame with no client buffer, no
    /// modeset and no flip queued behind it; returns whether the dumb buffers may go.
    pub(in crate::backend::kms) fn landed(&mut self, idle: bool) -> bool {
        self.0 = if idle { self.0.saturating_add(1) } else { 0 };
        self.0 >= FLIPS
    }

    pub(in crate::backend::kms) fn reset(&mut self) {
        self.0 = 0;
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::GpuStreak;

    #[stilra_unit::test]
    fn steady_gpu_flips_release_after_two() {
        let mut streak = GpuStreak::default();
        assert!(!streak.landed(true));
        assert!(streak.landed(true));
        assert!(streak.landed(true));
    }

    #[stilra_unit::test]
    fn a_dumb_or_client_frame_restarts_the_count() {
        let mut streak = GpuStreak::default();
        assert!(!streak.landed(true));
        assert!(!streak.landed(false));
        assert!(!streak.landed(true));
        assert!(streak.landed(true));
    }

    #[stilra_unit::test]
    fn a_modeset_reset_needs_two_new_flips() {
        let mut streak = GpuStreak::default();
        streak.landed(true);
        streak.reset();
        assert!(!streak.landed(true));
        assert!(streak.landed(true));
    }
}
