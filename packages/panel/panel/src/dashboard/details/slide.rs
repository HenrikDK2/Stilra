//! Slide of detail rows that changed place, for example the default device moving to the top.

use std::time::{Duration, Instant};

/// Time the rows take to settle at time scale 1.
const DURATION: Duration = Duration::from_millis(200);

/// Rows moving from where they were to where the list now puts them.
#[derive(Default)]
pub struct Slide {
    /// Per new row: how far above (negative) or below (positive) it started, in pixels.
    from: Vec<i32>,
    start: Option<Instant>,
    /// Eased share of the way still to go, 1 at the start and 0 when settled.
    left: f32,
}

impl Slide {
    /// Starts a slide when rows with the same key (`old`) now sit at other tops (`new`).
    /// A row without a key match appears in place.
    pub fn between<K: PartialEq>(old: &[(K, i32)], new: &[(K, i32)], now: Instant) -> Self {
        let mut taken = vec![false; old.len()];
        let from: Vec<i32> = new
            .iter()
            .map(|(key, top)| {
                let Some(found) = old
                    .iter()
                    .enumerate()
                    .position(|(index, (other, _))| !taken[index] && other == key)
                else {
                    return 0;
                };

                taken[found] = true;
                old[found].1 - top
            })
            .collect();

        if from.iter().all(|offset| *offset == 0) {
            return Self::default();
        }

        Self {
            from,
            start: Some(now),
            left: 1.,
        }
    }

    #[cfg(test)]
    fn moving(&self) -> bool {
        self.start.is_some()
    }

    /// Vertical shift of new row `index` now.
    pub fn offset(&self, index: usize) -> i32 {
        self.from
            .get(index)
            .map_or(0, |from| (*from as f32 * self.left).round() as i32)
    }

    /// Advances to `now`; true while another frame is needed. Without `animate` the rows
    /// jump to their places.
    pub fn step(&mut self, now: Instant, animate: bool) -> bool {
        let Some(start) = self.start else {
            return false;
        };

        let duration = DURATION / stilra_os::time::scale();
        let elapsed = now.saturating_duration_since(start);

        if !animate || elapsed >= duration {
            *self = Self::default();
            return false;
        }

        let t = elapsed.as_secs_f32() / duration.as_secs_f32();
        // Ease out cubic, like the card height.
        self.left = (1. - t).powi(3);

        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_that_swapped_start_at_each_others_place() {
        let now = Instant::now();
        let old = [("a", 0), ("b", 36), ("c", 72)];
        let new = [("b", 0), ("a", 36), ("c", 72)];
        let slide = Slide::between(&old, &new, now);

        assert!(slide.moving());
        assert_eq!(
            (slide.offset(0), slide.offset(1), slide.offset(2)),
            (36, -36, 0)
        );
    }

    #[test]
    fn unchanged_order_does_not_move() {
        let old = [("a", 0), ("b", 36)];

        assert!(!Slide::between(&old, &old, Instant::now()).moving());
    }

    #[test]
    fn settled_slide_asks_for_no_more_frames() {
        let now = Instant::now();
        let mut slide = Slide::between(&[("a", 0), ("b", 36)], &[("b", 0), ("a", 36)], now);

        assert!(slide.step(now + Duration::from_millis(50), true));
        assert!(slide.offset(0) > 0 && slide.offset(0) < 36);
        assert!(!slide.step(now + Duration::from_secs(1), true));
        assert_eq!(slide.offset(0), 0);
        assert!(!slide.moving());
    }

    #[test]
    fn reduced_motion_jumps_to_the_final_place() {
        let now = Instant::now();
        let mut slide = Slide::between(&[("a", 0), ("b", 36)], &[("b", 0), ("a", 36)], now);

        assert!(!slide.step(now, false));
        assert_eq!(slide.offset(0), 0);
    }
}
