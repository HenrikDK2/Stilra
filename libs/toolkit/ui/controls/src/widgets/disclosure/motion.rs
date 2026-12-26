use crate::interact::Ease;

/// One sampled fraction for a disclosure's icon, color, height and hit geometry.
/// Pass zero duration to settle immediately under reduced motion.
///
/// ```
/// use stilra_ui_controls::widgets::DisclosureMotion;
/// let mut ids = DisclosureMotion::default();
/// ids.toggle(10, 100_000_000);
/// assert!(ids.advance(50_000_010));
/// assert_eq!(ids.height(72), 36);
/// ```
#[derive(Default, Clone, Copy)]
pub struct DisclosureMotion {
    open: bool,
    amount: f32,
    from: f32,
    start: u64,
    duration: u64,
}

impl DisclosureMotion {
    /// Default duration before the session applies reduced motion or speed.
    pub const DURATION_MS: u64 = 100;

    pub fn resting(open: bool) -> Self {
        Self {
            open,
            amount: f32::from(open),
            ..Self::default()
        }
    }

    pub fn toggle(&mut self, now_ns: u64, duration_ns: u64) {
        self.advance(now_ns);
        self.open = !self.open;
        self.from = self.amount;
        self.start = now_ns;
        self.duration = duration_ns;
        if duration_ns == 0 || self.from == f32::from(self.open) {
            self.settle();
        }
    }

    pub fn settle(&mut self) {
        *self = Self::resting(self.open);
    }

    /// True when this frame should repaint, including the final frame.
    pub fn advance(&mut self, now_ns: u64) -> bool {
        if !self.moving() {
            return false;
        }
        let elapsed = now_ns.saturating_sub(self.start);
        if elapsed >= self.duration {
            self.settle();
        } else {
            let eased = Ease::smoothstep(elapsed as f32 / self.duration as f32);
            self.amount = eased.mul_add(f32::from(self.open) - self.from, self.from);
        }
        true
    }

    pub fn open(&self) -> bool {
        self.open
    }

    pub fn moving(&self) -> bool {
        self.duration != 0
    }

    pub fn amount(&self) -> f32 {
        self.amount
    }

    pub fn height(&self, full: i32) -> i32 {
        (full as f32 * self.amount).round() as i32
    }
}

#[test]
fn reverse_samples_current_frame_and_stops_at_rest() {
    let mut ids = DisclosureMotion::default();
    ids.toggle(0, 100);
    ids.toggle(50, 100);
    assert!(!ids.open());
    assert_eq!(ids.height(72), 36);
    assert!(ids.advance(100));
    assert_eq!(ids.height(72), 18);
    assert!(ids.advance(150));
    assert_eq!(ids.height(72), 0);
    assert!(!ids.advance(151));
    ids.toggle(152, 0);
    assert_eq!(ids.height(72), 72);
    assert!(!ids.moving());
}
