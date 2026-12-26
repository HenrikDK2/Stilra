use super::Ease;

/// Keyboard focus over `N` tab stops with an eased ring per stop. The ring shows only after
/// a key press and fades out on pointer input, so it never appears for mouse users.
///
/// ```text
/// let mut focus = stilra_ui_core::interact::FocusRing::<3>::new(0);
/// focus.tab(false, |_| true, 5);
/// assert_eq!(focus.stop(), 1);
/// assert!(focus.moving(5));
/// ```
#[derive(Clone, Copy, Debug)]
pub struct FocusRing<const N: usize> {
    stop: usize,
    keyboard: bool,
    ease: [Ease; N],
}

impl<const N: usize> Default for FocusRing<N> {
    fn default() -> Self {
        Self::new(0)
    }
}

impl<const N: usize> FocusRing<N> {
    pub fn new(stop: usize) -> Self {
        Self {
            stop: stop.min(N.saturating_sub(1)),
            keyboard: false,
            ease: [Ease::default(); N],
        }
    }

    /// Show the ring on `stop` after the owner moved focus by its own keys.
    pub fn goto(&mut self, stop: usize, now_ns: u64) {
        self.stop = stop.min(N.saturating_sub(1));
        self.key(now_ns);
    }

    pub fn stop(&self) -> usize {
        self.stop
    }

    /// Move to the next or previous stop `allowed` accepts, wrapping. Counts as a key press.
    pub fn tab(&mut self, backward: bool, allowed: impl Fn(usize) -> bool, now_ns: u64) {
        for step in 1..=N {
            let next = if backward {
                (self.stop + N - step % N) % N
            } else {
                (self.stop + step) % N
            };

            if allowed(next) {
                self.stop = next;
                self.key(now_ns);
                return;
            }
        }

        self.pointer(None, now_ns);
    }

    /// Any key press shows the ring on the current stop.
    pub fn key(&mut self, now_ns: u64) {
        self.keyboard = true;
        self.retarget(now_ns);
    }

    /// Pointer input moves focus to `stop` (if any) and hides the ring.
    pub fn pointer(&mut self, stop: Option<usize>, now_ns: u64) {
        self.stop = stop.unwrap_or(self.stop).min(N.saturating_sub(1));
        self.keyboard = false;
        self.retarget(now_ns);
    }

    fn retarget(&mut self, now_ns: u64) {
        for (index, ease) in self.ease.iter_mut().enumerate() {
            ease.set(self.keyboard && index == self.stop, now_ns);
        }
    }

    /// Ring visibility 0..=1 of `stop`.
    pub fn amount(&self, stop: usize, now_ns: u64) -> f32 {
        self.ease.get(stop).map_or(0.0, |ease| ease.amount(now_ns))
    }

    pub fn moving(&self, now_ns: u64) -> bool {
        self.ease.iter().any(|ease| ease.moving(now_ns))
    }
}

#[test]
fn empty_focus_and_out_of_range_stops() {
    let mut focus = super::Focus::default();
    focus.next(0);
    assert_eq!(focus.current(), None);
    let mut ring = FocusRing::<3>::new(usize::MAX);
    assert_eq!(ring.stop(), 2);
    ring.goto(0, 0);
    ring.pointer(Some(42), 1);
    assert_eq!(ring.stop(), 2);

    ring.tab(false, |_| false, 2);
    assert!(!ring.keyboard);
    ring.tab(false, |index| index == 1, 3);
    assert_eq!(ring.stop(), 1);
    assert_eq!(FocusRing::<0>::default().amount(0, 0), 0.0);
}
