//! The client buffer a surface holds between a commit and the frame that copies it.
//!
//! A GPU copy runs in a frame, so the committed buffer stays held until one records
//! it. Client buffers always carry the whole image: when a newer commit replaces the
//! hold, the older buffer is released unread and its damage is copied from the newer
//! one. The copy region is therefore all damage since the texture was last written,
//! read from the newest buffer only.
//!
//! A surface that gets no frame (hidden, occluded, output off) must not keep a
//! client's buffer: `Pending::expired` hands the hold back once it is older than a
//! deadline, and the caller copies it on the CPU and releases it.

/// Damage not yet in the texture and the buffer that holds its pixels.
pub struct Pending<B, R> {
    held: Option<B>,
    damage: Vec<R>,
    /// When the oldest damage in `damage` was committed.
    since_ns: u64,
}

impl<B, R> Default for Pending<B, R> {
    fn default() -> Self {
        Self {
            held: None,
            damage: Vec::new(),
            since_ns: 0,
        }
    }
}

impl<B: PartialEq, R> Pending<B, R> {
    /// Holds `buffer` for the commit's `damage`. Returns the replaced buffer when it
    /// is a different one: the caller releases it, its damage stays pending.
    pub fn commit(
        &mut self,
        buffer: B,
        damage: impl IntoIterator<Item = R>,
        now_ns: u64,
    ) -> Option<B> {
        if self.held.is_none() {
            self.since_ns = now_ns;
        }

        self.damage.extend(damage);

        match self.held.replace(buffer) {
            Some(old) if self.held.as_ref() != Some(&old) => Some(old),
            _ => None,
        }
    }

    /// The hold and its damage for the frame being recorded; the caller releases the
    /// buffer when that frame completes.
    pub fn take(&mut self) -> Option<(B, Vec<R>)> {
        let buffer = self.held.take()?;

        Some((buffer, std::mem::take(&mut self.damage)))
    }

    /// Like [`Pending::take`] once the oldest pending damage has waited `deadline_ns`
    /// for a frame; a newer commit does not restart the wait.
    pub fn expired(&mut self, now_ns: u64, deadline_ns: u64) -> Option<(B, Vec<R>)> {
        if now_ns.saturating_sub(self.since_ns) < deadline_ns {
            return None;
        }

        self.take()
    }

    pub fn is_held(&self) -> bool {
        self.held.is_some()
    }

    /// The held buffer.
    pub fn held(&self) -> Option<&B> {
        self.held.as_ref()
    }

    /// When the oldest pending damage was committed, while a buffer is held.
    pub fn since_ns(&self) -> Option<u64> {
        self.held.as_ref().map(|_| self.since_ns)
    }

    /// The pending damage, for callers that bound the list by merging rects.
    pub fn damage_mut(&mut self) -> &mut Vec<R> {
        &mut self.damage
    }
}

#[cfg(test)]
mod tests {
    use super::Pending;

    const DEADLINE: u64 = 50;

    #[test]
    fn a_frame_takes_the_newest_buffer_with_all_damage_since_the_last_write() {
        let mut pending = Pending::default();

        // Double buffering: A then B before any frame.
        assert_eq!(pending.commit('a', [1, 2], 0), None);
        assert_eq!(
            pending.commit('b', [3], 10),
            Some('a'),
            "A is released unread"
        );

        // The rows A damaged are copied from B, which holds the whole image.
        assert_eq!(pending.take(), Some(('b', vec![1, 2, 3])));
        assert!(!pending.is_held());
        assert_eq!(pending.take(), None);

        // The texture is current: the next commit starts a new region.
        assert_eq!(pending.commit('a', [4], 20), None);
        assert_eq!(pending.take(), Some(('a', vec![4])));
    }

    #[test]
    fn recommitting_the_held_buffer_releases_nothing() {
        let mut pending = Pending::default();

        pending.commit('a', [1], 0);
        assert_eq!(pending.commit('a', [2], 5), None);
        assert_eq!(pending.take(), Some(('a', vec![1, 2])));
    }

    #[test]
    fn a_surface_without_a_frame_gives_its_buffer_back_at_the_deadline() {
        let mut pending = Pending::default();

        pending.commit('a', [1], 100);
        assert_eq!(pending.expired(100 + DEADLINE - 1, DEADLINE), None);
        assert!(pending.is_held());
        assert_eq!(
            pending.expired(100 + DEADLINE, DEADLINE),
            Some(('a', vec![1]))
        );
        assert_eq!(
            pending.expired(1_000, DEADLINE),
            None,
            "nothing left to hold"
        );
    }

    #[test]
    fn replacing_the_hold_does_not_restart_the_deadline() {
        let mut pending = Pending::default();

        // A client committing faster than the deadline to a surface that never
        // composes still gets every buffer back in time.
        pending.commit('a', [1], 0);
        assert_eq!(pending.commit('b', [2], 40), Some('a'));
        assert_eq!(pending.expired(DEADLINE, DEADLINE), Some(('b', vec![1, 2])));

        // After the hand-back the wait starts with the next commit.
        pending.commit('c', [3], 60);
        assert_eq!(pending.expired(100, DEADLINE), None);
        assert_eq!(pending.expired(110, DEADLINE), Some(('c', vec![3])));
    }

    #[test]
    fn the_hold_reports_its_buffer_and_the_start_of_its_wait() {
        let mut pending = Pending::default();

        assert_eq!(pending.held(), None);
        assert_eq!(pending.since_ns(), None);

        pending.commit('a', [1, 2, 3], 7);
        pending.commit('b', [4], 9);
        assert_eq!(pending.held(), Some(&'b'));
        assert_eq!(pending.since_ns(), Some(7), "the oldest damage's commit");

        // A caller may shorten the list; the frame gets what it left.
        *pending.damage_mut() = vec![10];
        assert_eq!(pending.take(), Some(('b', vec![10])));
        assert_eq!(pending.since_ns(), None, "nothing waits after the frame");
    }

    #[test]
    fn a_clock_that_steps_back_never_expires_early() {
        let mut pending = Pending::default();

        pending.commit('a', [1], 500);
        assert_eq!(pending.expired(400, DEADLINE), None);
    }
}
