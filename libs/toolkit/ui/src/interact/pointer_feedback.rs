const DURATION_NS: u64 = 80_000_000;

#[derive(Clone, Copy)]
struct Tint<K> {
    key: K,
    start: u64,
    from: f32,
    to: f32,
}

impl<K> Tint<K> {
    fn amount(self, now: u64) -> f32
    where
        K: Copy,
    {
        let progress = now.saturating_sub(self.start).min(DURATION_NS) as f32 / DURATION_NS as f32;
        progress.mul_add(self.to - self.from, self.from)
    }

    fn moving(&self, now: u64) -> bool {
        self.from != self.to && now < self.start.saturating_add(DURATION_NS)
    }
}

/// Hover and press tint for the current button and the last button the pointer left.
/// Use a monotonic clock and schedule another frame only while a tint is moving.
/// ```
/// let mut feedback = stilra_ui::interact::PointerFeedback::default();
/// feedback.update(Some(4), false, 1);
/// assert!(feedback.moving(1, |key| key == 4));
/// ```
#[derive(Clone, Copy)]
pub struct PointerFeedback<K> {
    current: Option<Tint<K>>,
    previous: Option<Tint<K>>,
}

impl<K> Default for PointerFeedback<K> {
    fn default() -> Self {
        Self {
            current: None,
            previous: None,
        }
    }
}

impl<K: Copy + Eq> PointerFeedback<K> {
    /// Pass only enabled buttons. An empty target starts the exit transition.
    pub fn update(&mut self, target: Option<K>, pressed: bool, now: u64) {
        let strength = if pressed { 1.0 } else { 0.65 };
        let key = self.current.map(|tint| tint.key);

        if target == key && self.current.is_none_or(|tint| tint.to == strength) {
            return;
        }

        let next = target.map(|key| Tint {
            key,
            start: now,
            from: self.amount(key, now),
            to: strength,
        });

        if target != key
            && let Some(tint) = self.current
        {
            self.previous = Some(Tint {
                start: now,
                from: tint.amount(now),
                to: 0.0,
                ..tint
            });
        }

        self.current = next;
    }

    pub fn amount(&self, key: K, now: u64) -> f32 {
        [self.current, self.previous]
            .into_iter()
            .flatten()
            .find(|tint| tint.key == key)
            .map_or(0.0, |tint| tint.amount(now))
    }

    pub fn moving(&self, now: u64, includes: impl Fn(K) -> bool) -> bool {
        [self.current, self.previous]
            .into_iter()
            .flatten()
            .any(|tint| includes(tint.key) && tint.moving(now))
    }
}
