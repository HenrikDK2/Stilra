use super::PointerFeedback;

/// Pointer feedback sampled at a frame's presentation time. `S` is a fixed
/// scope (such as an output) prefixed to every key of a shared feedback.
/// ```
/// use stilra_ui_core::interact::{PointerFeedback, PointerPaint};
/// let feedback = PointerFeedback::<usize>::default();
/// assert_eq!(PointerPaint::new(&feedback, 0).amount(0), 0.0);
/// ```
#[derive(Clone, Copy)]
pub struct PointerPaint<'a, K, S = ()> {
    feedback: &'a PointerFeedback<K>,
    scope: S,
    now: u64,
}

impl<'a, K> PointerPaint<'a, K> {
    pub fn new(feedback: &'a PointerFeedback<K>, now: u64) -> Self {
        Self {
            feedback,
            scope: (),
            now,
        }
    }
}

impl<K: Copy + Eq> PointerPaint<'_, K> {
    pub fn amount(self, key: K) -> f32 {
        self.feedback.amount(key, self.now)
    }
}

impl<'a, S, T> PointerPaint<'a, (S, T), S> {
    pub fn scoped(feedback: &'a PointerFeedback<(S, T)>, scope: S, now: u64) -> Self {
        Self {
            feedback,
            scope,
            now,
        }
    }
}

impl<S: Copy + Eq, T: Copy + Eq> PointerPaint<'_, (S, T), S> {
    /// Amount for `target` within this scope; zero without a sample.
    /// ```
    /// use stilra_ui_core::interact::PointerPaint;
    /// assert_eq!(PointerPaint::<(u8, u8), u8>::amount_in(None, 0), 0.0);
    /// ```
    pub fn amount_in(pointer: Option<Self>, target: T) -> f32 {
        pointer.map_or(0.0, |p| p.feedback.amount((p.scope, target), p.now))
    }
}
