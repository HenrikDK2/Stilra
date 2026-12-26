use super::{Damage, Rect};

use std::ops::Range;

impl Damage {
    /// Disjoint clipped scanlines for full-width CPU conversions. No heap allocation.
    pub fn rows(&self, bounds: Rect) -> impl Iterator<Item = Range<usize>> {
        let mut rows = [(0, 0); super::LIMIT];
        let mut len = 0;
        for rect in self
            .iter()
            .map(|rect| rect.clip(bounds))
            .filter(|r| !r.is_empty())
        {
            rows[len] = (rect.y as usize, (rect.y + rect.h) as usize);
            len += 1;
        }
        rows[..len].sort_unstable();
        let mut count = 0;
        for i in 0..len {
            let (start, end) = rows[i];
            if count != 0 && start <= rows[count - 1].1 {
                rows[count - 1].1 = rows[count - 1].1.max(end);
            } else {
                rows[count] = (start, end);
                count += 1;
            }
        }
        rows.into_iter().take(count).map(|(start, end)| start..end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_horizontal_bands_decode_once() {
        let mut d = Damage::new(1920, 1080);
        for x in [0, 1024] {
            d.add(Rect::new(x, 10, 50, 100));
        }
        let rows = d.rows(Rect::new(0, 0, 1920, 1080));
        assert_eq!(rows.map(|band| band.len() * 1920).sum::<usize>(), 192_000);
    }

    #[test]
    fn merge_touching_and_overlapping_rows_but_preserve_gaps() {
        let mut d = Damage::new(100, 100);
        for (x, y) in [(1, 60), (2, 20), (3, 0), (4, 16), (5, 80)] {
            d.add(Rect::new(x, y, 1, 20));
        }

        assert_eq!(
            d.rows(Rect::new(0, 0, 100, 100)).collect::<Vec<_>>(),
            [0..40, 60..100]
        );
    }

    #[test]
    fn reject_outside_columns_and_clip_rows_before_merging() {
        let mut d = Damage::new(100, 100);
        d.add(Rect::new(80, 0, 10, 80));
        d.add(Rect::new(10, 50, 5, 50));
        assert_eq!(d.rows(Rect::new(0, 0, 40, 70)).next(), Some(50..70));
        assert!(d.rows(Rect::new(0, 0, 1, 1)).next().is_none());
    }
}
