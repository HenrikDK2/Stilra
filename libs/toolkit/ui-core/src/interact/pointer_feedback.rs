const TINT_DURATION_NS: u64 = 80_000_000;

/// Hit result for one interactive surface. Enabled actions carry the same ID
/// through activation and paint. Other hits keep their purpose-specific cursor.
/// ```text
/// use stilra_ui_core::interact::PointerHit;
/// let save = PointerHit::Action(0);
/// assert_eq!(save.action(), Some(0));
/// ```
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum PointerHit<K> {
    #[default]
    None,
    Action(K),
    /// An enabled control that handles its own presses. Show a hand without
    /// asking the host to convert its click to a matched release.
    Pointer,
    Text,
    Drag,
    Grabbing,
    Crosshair,
    Resize(ResizeCursor),
}

/// Cursor axes for a resize target or an active resize.
/// ```text
/// use stilra_ui_core::interact::{PointerHit, ResizeCursor};
/// let hit = PointerHit::<()>::Resize(ResizeCursor::Horizontal);
/// assert_eq!(hit.action(), None);
/// ```
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ResizeCursor {
    Horizontal,
    Vertical,
    DownRight,
    DownLeft,
}

impl<K: Copy> PointerHit<K> {
    pub fn action(self) -> Option<K> {
        match self {
            Self::Action(key) => Some(key),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
struct Tint<K> {
    key: K,
    start_monotonic_ns: u64,
    from: f32,
    to: f32,
}

impl<K> Tint<K> {
    fn amount(self, monotonic_ns: u64) -> f32
    where
        K: Copy,
    {
        let elapsed_ns = monotonic_ns.saturating_sub(self.start_monotonic_ns);
        let progress = elapsed_ns.min(TINT_DURATION_NS) as f32 / TINT_DURATION_NS as f32;
        progress.mul_add(self.to - self.from, self.from)
    }

    fn moving(&self, monotonic_ns: u64) -> bool {
        let deadline_ns = self.start_monotonic_ns.saturating_add(TINT_DURATION_NS);

        self.from != self.to && monotonic_ns < deadline_ns
    }
}

/// Hover and press tint for the current button and the last button the pointer left.
/// Pass monotonic nanoseconds and schedule another frame only while a tint is moving.
/// ```text
/// let mut feedback = stilra_ui_core::interact::PointerFeedback::default();
/// feedback.update(Some(4), false, 1);
/// assert!(feedback.moving(1, |key| key == 4));
/// ```
#[derive(Clone, Copy)]
pub struct PointerFeedback<K> {
    current: Option<Tint<K>>,
    previous: Option<Tint<K>>,
    pressed: Option<K>,
}

impl<K> Default for PointerFeedback<K> {
    fn default() -> Self {
        Self {
            current: None,
            previous: None,
            pressed: None,
        }
    }
}

impl<K: Copy + Eq> PointerFeedback<K> {
    /// Currently hovered enabled action.
    pub fn hovered(&self) -> Option<K> {
        self.current.map(|tint| tint.key)
    }

    /// Original press while the pointer remains over the enabled action.
    pub fn pressed(&self) -> Option<K> {
        self.pressed
    }

    /// Resolve a primary button event against the same enabled hit used for paint.
    /// Activation occurs on release only while the original press is still live.
    pub fn button(
        &mut self,
        hit: PointerHit<K>,
        pressed: bool,
        monotonic_ns: u64,
    ) -> (bool, Option<K>) {
        let target = hit.action();

        let activated = if pressed {
            self.press(target);
            None
        } else {
            self.take_press().filter(|key| Some(*key) == target)
        };

        (self.track(target, monotonic_ns), activated)
    }

    /// Begin a press on an enabled target.
    pub fn press(&mut self, target: Option<K>) {
        self.pressed = target;
    }

    /// End the press and return its origin for release hit testing.
    pub fn take_press(&mut self) -> Option<K> {
        self.pressed.take()
    }

    /// Cancel an action once the pointer leaves its enabled hit area.
    pub fn track(&mut self, target: Option<K>, monotonic_ns: u64) -> bool {
        self.pressed = self.pressed.filter(|key| Some(*key) == target);
        self.update(target, self.pressed.is_some(), monotonic_ns)
    }

    /// Pass only enabled buttons. An empty target starts the exit transition.
    pub fn update(&mut self, target: Option<K>, pressed: bool, monotonic_ns: u64) -> bool {
        let strength = if pressed { 1.0 } else { 0.65 };
        let key = self.current.map(|tint| tint.key);

        if target == key && self.current.is_none_or(|tint| tint.to == strength) {
            return false;
        }

        let next = target.map(|key| Tint {
            key,
            start_monotonic_ns: monotonic_ns,
            from: self.amount(key, monotonic_ns),
            to: strength,
        });

        if target != key
            && let Some(tint) = self.current
        {
            self.previous = Some(Tint {
                start_monotonic_ns: monotonic_ns,
                from: tint.amount(monotonic_ns),
                to: 0.0,
                ..tint
            });
        }

        self.current = next;

        true
    }

    pub fn amount(&self, key: K, monotonic_ns: u64) -> f32 {
        [self.current, self.previous]
            .into_iter()
            .flatten()
            .find(|tint| tint.key == key)
            .map_or(0.0, |tint| tint.amount(monotonic_ns))
    }

    pub fn moving(&self, monotonic_ns: u64, includes: impl Fn(K) -> bool) -> bool {
        [self.current, self.previous]
            .into_iter()
            .flatten()
            .any(|tint| includes(tint.key) && tint.moving(monotonic_ns))
    }
}
