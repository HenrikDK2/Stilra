//! A translucent HDR image needs the SDR backdrop in the scene attachment.
//! Where SDR also lies above, that attachment holds the complete SDR composite
//! instead. Keep the two sets disjoint so neither path blends a pixel twice.
use wm_core::layout::Rect;

const MAX_PIECES: usize = 64;

#[derive(Default)]
pub(in crate::render) struct Coverage {
    pub(in crate::render) native: Vec<Rect>,
    pub(in crate::render) shadow: Vec<Rect>,
    next: Vec<Rect>,
}

impl Coverage {
    pub(super) fn clear(&mut self) {
        self.native.clear();
        self.shadow.clear();
    }

    /// Bound work for pathological overlapping stacks. The caller falls
    /// back to the complete SDR composite if the split would grow too large.
    pub(super) fn cut(&mut self, area: Rect, overlap: Rect) -> bool {
        if self.native.is_empty() && self.shadow.is_empty() {
            self.native.push(area);
        }

        self.next.clear();
        for &piece in &self.native {
            let covered = piece.clip(overlap);
            if !covered.is_empty() {
                self.shadow.push(covered);
            }

            self.next.extend(piece.subtract(overlap));
            if self.shadow.len() + self.next.len() > MAX_PIECES {
                return false;
            }
        }

        std::mem::swap(&mut self.native, &mut self.next);
        true
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;

    #[stilra_unit::test]
    fn overlapping_foregrounds_partition_once_and_bound_fragmentation() {
        let area = Rect::new(0, 0, MAX_PIECES as i32 * 2, 1);
        let mut coverage = Coverage::default();
        for x in [2, 3, 2] {
            assert!(coverage.cut(area, Rect::new(x, 0, 3, 1)));
        }

        for x in 0..area.w {
            let at = Rect::new(x, 0, 1, 1);
            let count = |pieces: &[Rect]| pieces.iter().filter(|r| r.clip(at) == at).count();
            assert_eq!(count(&coverage.native) + count(&coverage.shadow), 1);
            assert_eq!(count(&coverage.shadow), usize::from((2..6).contains(&x)));
        }

        coverage.clear();
        assert!(
            !(0..area.w)
                .step_by(2)
                .all(|x| coverage.cut(area, Rect::new(x, 0, 1, 1)))
        );
    }
}
