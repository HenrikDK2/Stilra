/// Duration of every state transition: hover, press, focus, selection, disabled.
pub const EASE_NS: u64 = 120_000_000;

/// Slack after the end of a transition that still asks for a frame (a few at 60 Hz).
const SETTLE_NS: u64 = 50_000_000;

/// One eased value between 0 (state off) and 1 (state on). Retarget at any time:
/// the new transition starts from the value reached so far, so reversals never jump.
///
/// ```text
/// let mut ease = stilra_ui_core::interact::Ease::default();
/// ease.set(true, 10);
/// assert!(ease.moving(10));
/// assert_eq!(ease.amount(10), 0.0);
/// assert_eq!(ease.amount(10 + stilra_ui_core::interact::EASE_NS), 1.0);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ease {
    from: f32,
    to: f32,
    start_ns: u64,
}

impl Ease {
    /// A value that already rests at `on`, without a transition.
    pub fn resting(on: bool) -> Self {
        let value = if on { 1.0 } else { 0.0 };

        Self {
            from: value,
            to: value,
            start_ns: 0,
        }
    }

    /// Head for `on` from the current value. Returns whether anything changed.
    pub fn set(&mut self, on: bool, now_ns: u64) -> bool {
        let to = if on { 1.0 } else { 0.0 };

        if to == self.to {
            return false;
        }

        *self = Self {
            from: self.amount(now_ns),
            to,
            start_ns: now_ns,
        };

        true
    }

    /// Eased value at `now_ns` (smoothstep), 0..=1.
    pub fn amount(&self, now_ns: u64) -> f32 {
        let linear =
            (now_ns.saturating_sub(self.start_ns).min(EASE_NS) as f32 / EASE_NS as f32).min(1.0);
        let eased = Self::smoothstep(linear);

        eased.mul_add(self.to - self.from, self.from)
    }

    pub fn smoothstep(linear: f32) -> f32 {
        linear * linear * 2.0f32.mul_add(-linear, 3.0)
    }

    /// Whether another frame is needed to finish the transition. It stays true for one frame
    /// past the end, so the settled value is painted and no frame is left mid-ease.
    pub fn moving(&self, now_ns: u64) -> bool {
        self.from != self.to && now_ns < self.start_ns.saturating_add(EASE_NS + SETTLE_NS)
    }
}
